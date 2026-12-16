//! Structure-of-arrays projectile storage.

use crate::id::BulletId;
use crate::layer::Layer;
use engine_core::{Angle, Fixed, StateHasher, Vec2Fx};

/// Opaque appearance index; the presentation layer decides what it looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SpriteId(pub u16);

/// How a projectile integrates each tick. Chosen automatically from its
/// spawn parameters so cheap bullets take the cheap path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Motion {
    /// `position += velocity`
    Linear = 0,
    /// `velocity += acceleration; position += velocity` (falling rain)
    Accelerating = 1,
    /// Velocity also rotates by a fixed angle each tick (spirals, curves).
    Angular = 2,
}

/// Everything needed to create one projectile. Velocities and accelerations
/// are per tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BulletSpawn {
    pub position: Vec2Fx,
    pub velocity: Vec2Fx,
    pub acceleration: Vec2Fx,
    /// Rotation applied to the velocity every tick.
    pub angular_velocity: Angle,
    /// Ticks until expiry; `0` means "until it leaves the bounds".
    pub lifetime: u32,
    pub radius: Fixed,
    pub layer: Layer,
    pub sprite: SpriteId,
    /// Move to another layer once the projectile is this old.
    pub layer_change: Option<LayerChange>,
    /// Split, re-aim or change speed once the projectile is this old.
    pub transform: Option<Transform>,
}

/// A scheduled move to another layer (e.g. a projectile that changes colour
/// mid-flight).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerChange {
    /// Age in ticks at which the change happens (at least 1).
    pub at_age: u32,
    pub to: Layer,
}

/// Where the pieces of a [`Transform`] point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransformAim {
    /// The projectile's current heading, turned by this angle.
    Heading(Angle),
    /// Towards the target passed to
    /// [`BulletWorld::apply_transforms`] (usually the player), turned by
    /// this angle.
    Target(Angle),
}

/// A delayed transformation: once the projectile is `at_age` ticks old it
/// is replaced by `split` projectiles fanned over `spread`, centred on
/// `aim`. The pieces keep its size and layer, fly straight and do not
/// transform again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transform {
    /// Age in ticks (at least 1).
    pub at_age: u32,
    /// Pieces to split into (1 = just change course).
    pub split: u16,
    /// Total width of the fan of pieces.
    pub spread: Angle,
    /// New speed per tick; `None` keeps the current speed.
    pub speed: Option<Fixed>,
    pub aim: TransformAim,
    /// New appearance; `None` keeps the current one.
    pub sprite: Option<SpriteId>,
}

impl BulletSpawn {
    fn motion(&self) -> Motion {
        if self.angular_velocity != Angle::ZERO {
            Motion::Angular
        } else if self.acceleration != Vec2Fx::ZERO {
            Motion::Accelerating
        } else {
            Motion::Linear
        }
    }
}

/// Axis-aligned rectangle; projectiles whose centre leaves it are removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub min: Vec2Fx,
    pub max: Vec2Fx,
}

impl Bounds {
    /// A rectangle from the origin to `size`, grown by `margin` on all sides.
    pub fn with_margin(size: Vec2Fx, margin: Fixed) -> Bounds {
        let m = Vec2Fx::new(margin, margin);
        Bounds {
            min: -m,
            max: size + m,
        }
    }

    #[inline]
    pub fn contains(&self, p: Vec2Fx) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    generation: u32,
    /// Index into the dense arrays, or `FREE`.
    dense: u32,
}

const FREE: u32 = u32::MAX;

/// Densely packed projectile storage.
///
/// All arrays share one index space; only methods on this type mutate them,
/// which keeps them aligned. Iteration order is the dense order, which is a
/// pure function of the spawn/remove history and therefore deterministic.
pub struct BulletWorld {
    ids: Vec<BulletId>,
    previous_position: Vec<Vec2Fx>,
    position: Vec<Vec2Fx>,
    velocity: Vec<Vec2Fx>,
    acceleration: Vec<Vec2Fx>,
    angular_velocity: Vec<Angle>,
    age: Vec<u32>,
    lifetime: Vec<u32>,
    radius: Vec<Fixed>,
    layer: Vec<Layer>,
    sprite: Vec<SpriteId>,
    motion: Vec<Motion>,
    /// Game-owned bit flags per projectile (e.g. "already grazed").
    marks: Vec<u8>,
    /// Ticks the projectile stays fully stopped.
    frozen: Vec<u16>,
    /// Ticks left in the ramp back to full speed after a freeze.
    ramp_left: Vec<u16>,
    /// Age at which the layer changes to `next_layer`; 0 = never.
    change_at: Vec<u32>,
    next_layer: Vec<Layer>,
    /// Number of projectiles with a pending layer change, so `update` can
    /// skip the check when there are none.
    pending_changes: usize,
    transform: Vec<Option<Transform>>,
    /// Number of projectiles with a pending transform.
    pending_transforms: usize,
    /// Pieces produced by transforms, reused between ticks.
    pieces: Vec<BulletSpawn>,
    /// Length of that ramp.
    ramp_total: Vec<u16>,
    /// False when no projectile is frozen or ramping, so `update` can skip
    /// the per-projectile suspension checks entirely.
    any_suspended: bool,

    slots: Vec<Slot>,
    free_slots: Vec<u32>,
    pending: Vec<BulletSpawn>,
    capacity: usize,
    /// Spawns rejected because the world was full (a pattern budget signal).
    dropped_spawns: u64,
}

impl BulletWorld {
    /// Preallocate storage for `capacity` live projectiles. Spawns beyond the
    /// capacity are dropped and counted rather than reallocating.
    pub fn with_capacity(capacity: usize) -> Self {
        BulletWorld {
            ids: Vec::with_capacity(capacity),
            previous_position: Vec::with_capacity(capacity),
            position: Vec::with_capacity(capacity),
            velocity: Vec::with_capacity(capacity),
            acceleration: Vec::with_capacity(capacity),
            angular_velocity: Vec::with_capacity(capacity),
            age: Vec::with_capacity(capacity),
            lifetime: Vec::with_capacity(capacity),
            radius: Vec::with_capacity(capacity),
            layer: Vec::with_capacity(capacity),
            sprite: Vec::with_capacity(capacity),
            motion: Vec::with_capacity(capacity),
            marks: Vec::with_capacity(capacity),
            frozen: Vec::with_capacity(capacity),
            ramp_left: Vec::with_capacity(capacity),
            ramp_total: Vec::with_capacity(capacity),
            change_at: Vec::with_capacity(capacity),
            next_layer: Vec::with_capacity(capacity),
            pending_changes: 0,
            transform: Vec::with_capacity(capacity),
            pending_transforms: 0,
            pieces: Vec::new(),
            any_suspended: false,
            slots: Vec::with_capacity(capacity),
            free_slots: Vec::with_capacity(capacity),
            pending: Vec::with_capacity(capacity),
            capacity,
            dropped_spawns: 0,
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn dropped_spawns(&self) -> u64 {
        self.dropped_spawns
    }

    /// Queue a projectile. It becomes live at the next
    /// [`commit_spawns`](Self::commit_spawns), so emitters running during a
    /// tick never observe each other's new bullets.
    pub fn queue(&mut self, spawn: BulletSpawn) {
        if self.ids.len() + self.pending.len() >= self.capacity {
            self.dropped_spawns += 1;
            return;
        }
        self.pending.push(spawn);
    }

    /// Make all queued projectiles live, in queue order.
    pub fn commit_spawns(&mut self) {
        // Swap out so `insert` can borrow `self` mutably; capacity is kept.
        let mut pending = std::mem::take(&mut self.pending);
        for spawn in pending.drain(..) {
            self.insert(spawn);
        }
        self.pending = pending;
    }

    fn insert(&mut self, s: BulletSpawn) -> BulletId {
        let dense = self.ids.len() as u32;
        let slot = match self.free_slots.pop() {
            Some(slot) => {
                self.slots[slot as usize].dense = dense;
                slot
            }
            None => {
                self.slots.push(Slot {
                    generation: 0,
                    dense,
                });
                (self.slots.len() - 1) as u32
            }
        };
        let id = BulletId {
            slot,
            generation: self.slots[slot as usize].generation,
        };
        self.ids.push(id);
        self.previous_position.push(s.position);
        self.position.push(s.position);
        self.velocity.push(s.velocity);
        self.acceleration.push(s.acceleration);
        self.angular_velocity.push(s.angular_velocity);
        self.age.push(0);
        self.lifetime.push(s.lifetime);
        self.radius.push(s.radius);
        self.layer.push(s.layer);
        self.sprite.push(s.sprite);
        self.motion.push(s.motion());
        self.marks.push(0);
        self.frozen.push(0);
        self.ramp_left.push(0);
        self.ramp_total.push(0);
        if s.transform.is_some() {
            self.pending_transforms += 1;
        }
        self.transform.push(s.transform.map(|t| Transform {
            at_age: t.at_age.max(1),
            ..t
        }));
        match s.layer_change {
            Some(c) => {
                self.change_at.push(c.at_age.max(1));
                self.next_layer.push(c.to);
                self.pending_changes += 1;
            }
            None => {
                self.change_at.push(0);
                self.next_layer.push(s.layer);
            }
        }
        id
    }

    /// Dense index of a live projectile.
    pub fn index_of(&self, id: BulletId) -> Option<usize> {
        let slot = self.slots.get(id.slot as usize)?;
        (slot.generation == id.generation && slot.dense != FREE).then_some(slot.dense as usize)
    }

    pub fn contains(&self, id: BulletId) -> bool {
        self.index_of(id).is_some()
    }

    /// Remove by id. Returns false if the projectile was already gone.
    pub fn remove(&mut self, id: BulletId) -> bool {
        match self.index_of(id) {
            Some(index) => {
                self.remove_at(index);
                true
            }
            None => false,
        }
    }

    /// Swap-remove the projectile at a dense index.
    fn remove_at(&mut self, index: usize) {
        let id = self.ids[index];
        let slot = &mut self.slots[id.slot as usize];
        slot.generation = slot.generation.wrapping_add(1);
        slot.dense = FREE;
        self.free_slots.push(id.slot);

        self.ids.swap_remove(index);
        self.previous_position.swap_remove(index);
        self.position.swap_remove(index);
        self.velocity.swap_remove(index);
        self.acceleration.swap_remove(index);
        self.angular_velocity.swap_remove(index);
        self.age.swap_remove(index);
        self.lifetime.swap_remove(index);
        self.radius.swap_remove(index);
        self.layer.swap_remove(index);
        self.sprite.swap_remove(index);
        self.motion.swap_remove(index);
        self.marks.swap_remove(index);
        self.frozen.swap_remove(index);
        self.ramp_left.swap_remove(index);
        self.ramp_total.swap_remove(index);
        if self.change_at.swap_remove(index) != 0 {
            self.pending_changes -= 1;
        }
        self.next_layer.swap_remove(index);
        if self.transform.swap_remove(index).is_some() {
            self.pending_transforms -= 1;
        }

        if let Some(moved) = self.ids.get(index) {
            self.slots[moved.slot as usize].dense = index as u32;
        }
    }

    /// Remove every projectile (e.g. a bullet cancel) and any pending spawns.
    pub fn clear(&mut self) {
        while !self.ids.is_empty() {
            self.remove_at(self.ids.len() - 1);
        }
        self.pending.clear();
    }

    /// Integrate one tick of motion.
    ///
    /// Suspended projectiles (see [`suspend_within`](Self::suspend_within))
    /// move at a reduced rate: not at all while frozen, then linearly faster
    /// until they are back at full speed. Their stored velocity is never
    /// changed, so they resume exactly the trajectory they had.
    pub fn update(&mut self) {
        self.previous_position.copy_from_slice(&self.position);
        let check_suspension = self.any_suspended;
        self.any_suspended = false;
        for i in 0..self.ids.len() {
            if check_suspension && (self.frozen[i] > 0 || self.ramp_left[i] > 0) {
                self.update_suspended(i);
                self.any_suspended |= self.frozen[i] > 0 || self.ramp_left[i] > 0;
                continue;
            }
            match self.motion[i] {
                Motion::Linear => {}
                Motion::Accelerating => self.velocity[i] += self.acceleration[i],
                Motion::Angular => {
                    self.velocity[i] =
                        self.velocity[i].rotate(self.angular_velocity[i]) + self.acceleration[i];
                }
            }
            self.position[i] += self.velocity[i];
            self.age[i] += 1;
        }
        if self.pending_changes > 0 {
            self.apply_layer_changes();
        }
    }

    /// Move projectiles whose scheduled layer change has come due.
    fn apply_layer_changes(&mut self) {
        for i in 0..self.ids.len() {
            if self.change_at[i] != 0 && self.age[i] >= self.change_at[i] {
                self.layer[i] = self.next_layer[i];
                self.change_at[i] = 0;
                self.pending_changes -= 1;
            }
        }
    }

    /// Replace projectiles whose [`Transform`] has come due with their
    /// pieces, which are live at once. `target` is what
    /// [`TransformAim::Target`] aims at. Call after [`update`](Self::update).
    /// Pieces beyond the capacity are dropped and counted.
    pub fn apply_transforms(&mut self, target: Vec2Fx) {
        if self.pending_transforms == 0 {
            return;
        }
        let mut pieces = std::mem::take(&mut self.pieces);
        // Backwards, so the swap-remove only moves projectiles already seen.
        for i in (0..self.ids.len()).rev() {
            let Some(t) = self.transform[i] else { continue };
            if self.age[i] < t.at_age {
                continue;
            }
            let position = self.position[i];
            let velocity = self.velocity[i];
            let centre = match t.aim {
                TransformAim::Heading(turn) => velocity.angle() + turn,
                TransformAim::Target(turn) => (target - position).angle() + turn,
            };
            let speed = t.speed.unwrap_or_else(|| velocity.length());
            let count = i64::from(t.split.max(1));
            let step = if count > 1 {
                t.spread.0 as i64 / (count - 1)
            } else {
                0
            };
            let half = if count > 1 { t.spread.0 as i64 / 2 } else { 0 };
            for k in 0..count {
                let angle = centre + Angle((k * step - half) as i32 as u32);
                pieces.push(BulletSpawn {
                    position,
                    velocity: Vec2Fx::from_angle(angle, speed),
                    acceleration: Vec2Fx::ZERO,
                    angular_velocity: Angle::ZERO,
                    lifetime: 0,
                    radius: self.radius[i],
                    layer: self.layer[i],
                    sprite: t.sprite.unwrap_or(self.sprite[i]),
                    layer_change: None,
                    transform: None,
                });
            }
            self.remove_at(i);
        }
        for piece in pieces.drain(..) {
            if self.ids.len() + self.pending.len() >= self.capacity {
                self.dropped_spawns += 1;
            } else {
                self.insert(piece);
            }
        }
        self.pieces = pieces;
    }

    /// Ticks until each projectile changes layer (`None` if it won't), for
    /// presentation hints.
    pub fn layer_change_in(&self, i: usize) -> Option<(u32, Layer)> {
        (self.change_at[i] != 0).then(|| {
            (
                self.change_at[i].saturating_sub(self.age[i]),
                self.next_layer[i],
            )
        })
    }

    fn update_suspended(&mut self, i: usize) {
        let scale = self.motion_scale(i);
        if self.frozen[i] > 0 {
            self.frozen[i] -= 1;
            return; // fully stopped; does not age either
        }
        self.ramp_left[i] -= 1;
        match self.motion[i] {
            Motion::Linear => {}
            Motion::Accelerating => self.velocity[i] += self.acceleration[i].scale(scale),
            Motion::Angular => {
                let turn = self.angular_velocity[i].0 as i32 as i64 * scale.raw() as i64;
                let turn = Angle((turn >> Fixed::FRAC_BITS) as i32 as u32);
                self.velocity[i] =
                    self.velocity[i].rotate(turn) + self.acceleration[i].scale(scale);
            }
        }
        self.position[i] += self.velocity[i].scale(scale);
        self.age[i] += 1;
    }

    /// How fast projectile `i` currently moves relative to normal, in `[0, 1]`.
    pub fn motion_scale(&self, i: usize) -> Fixed {
        if self.frozen[i] > 0 {
            Fixed::ZERO
        } else if self.ramp_left[i] > 0 {
            let done = (self.ramp_total[i] - self.ramp_left[i]) as i32;
            Fixed::from_ratio(done, self.ramp_total[i] as i32)
        } else {
            Fixed::ONE
        }
    }

    /// Stop every projectile on a layer in `mask` whose centre is within
    /// `radius` of `center` for `freeze_ticks`, then ramp it back to full
    /// speed over `ramp_ticks`. Calling it again on a frozen projectile
    /// extends the freeze. Returns how many projectiles were affected.
    pub fn suspend_within(
        &mut self,
        center: Vec2Fx,
        radius: Fixed,
        mask: crate::LayerMask,
        freeze_ticks: u16,
        ramp_ticks: u16,
    ) -> usize {
        let r = radius.raw() as i64;
        let r_sq = r * r;
        let mut count = 0;
        for i in 0..self.ids.len() {
            if !mask.contains(self.layer[i]) {
                continue;
            }
            if (self.position[i] - center).length_squared_raw() > r_sq {
                continue;
            }
            self.frozen[i] = self.frozen[i].max(freeze_ticks);
            self.ramp_left[i] = ramp_ticks;
            self.ramp_total[i] = ramp_ticks;
            count += 1;
        }
        self.any_suspended |= count > 0;
        count
    }

    /// Replace the velocity of the projectile at a dense index (steering,
    /// homing). Its motion becomes linear unless it was curving or
    /// accelerating, which continue from the new velocity.
    pub fn set_velocity(&mut self, index: usize, velocity: Vec2Fx) {
        self.velocity[index] = velocity;
    }

    /// Game-owned flag bits of every projectile.
    pub fn marks(&self) -> &[u8] {
        &self.marks
    }

    /// Set (OR in) flag bits on the projectile at a dense index.
    pub fn add_marks(&mut self, index: usize, bits: u8) {
        self.marks[index] |= bits;
    }

    /// Remove projectiles that expired or left `bounds`. Returns how many.
    pub fn cleanup(&mut self, bounds: &Bounds) -> usize {
        let before = self.ids.len();
        let mut i = 0;
        while i < self.ids.len() {
            let expired = self.lifetime[i] != 0 && self.age[i] >= self.lifetime[i];
            if expired || !bounds.contains(self.position[i]) {
                // The last element moves into `i`; examine it next.
                self.remove_at(i);
            } else {
                i += 1;
            }
        }
        before - self.ids.len()
    }

    // ---- read-only views (all the same length, indexed densely) ----

    pub fn ids(&self) -> &[BulletId] {
        &self.ids
    }
    pub fn positions(&self) -> &[Vec2Fx] {
        &self.position
    }
    pub fn previous_positions(&self) -> &[Vec2Fx] {
        &self.previous_position
    }
    pub fn velocities(&self) -> &[Vec2Fx] {
        &self.velocity
    }
    pub fn radii(&self) -> &[Fixed] {
        &self.radius
    }
    pub fn layers(&self) -> &[Layer] {
        &self.layer
    }
    pub fn sprites(&self) -> &[SpriteId] {
        &self.sprite
    }
    pub fn ages(&self) -> &[u32] {
        &self.age
    }

    /// Feed all simulation-relevant state into a hasher, in dense order.
    pub fn hash_into(&self, h: &mut StateHasher) {
        h.write_u64(self.ids.len() as u64);
        h.write_u64(self.dropped_spawns);
        for i in 0..self.ids.len() {
            let id = self.ids[i];
            h.write_u32(id.slot);
            h.write_u32(id.generation);
            for v in [
                self.position[i],
                self.previous_position[i],
                self.velocity[i],
                self.acceleration[i],
            ] {
                h.write_i32(v.x.raw());
                h.write_i32(v.y.raw());
            }
            h.write_u32(self.angular_velocity[i].0);
            h.write_u32(self.age[i]);
            h.write_u32(self.lifetime[i]);
            h.write_i32(self.radius[i].raw());
            h.write_u8(self.layer[i].0);
            h.write_u32(self.sprite[i].0 as u32);
            h.write_u8(self.marks[i]);
            h.write_u32(self.frozen[i] as u32);
            h.write_u32(self.ramp_left[i] as u32);
            h.write_u32(self.ramp_total[i] as u32);
            h.write_u32(self.change_at[i]);
            h.write_u8(self.next_layer[i].0);
            if let Some(t) = self.transform[i] {
                h.write_u32(t.at_age);
                h.write_u32(u32::from(t.split));
                h.write_u32(t.spread.0);
                h.write_i32(t.speed.map_or(-1, Fixed::raw));
                let (kind, turn) = match t.aim {
                    TransformAim::Heading(a) => (0, a),
                    TransformAim::Target(a) => (1, a),
                };
                h.write_u8(kind);
                h.write_u32(turn.0);
                h.write_u32(t.sprite.map_or(u32::MAX, |s| u32::from(s.0)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawn_at(x: i32, y: i32, vx: i32) -> BulletSpawn {
        BulletSpawn {
            position: Vec2Fx::from_ints(x, y),
            velocity: Vec2Fx::from_ints(vx, 0),
            acceleration: Vec2Fx::ZERO,
            angular_velocity: Angle::ZERO,
            lifetime: 0,
            radius: Fixed::from_int(5),
            layer: Layer(0),
            sprite: SpriteId(0),
            layer_change: None,
            transform: None,
        }
    }

    fn bounds() -> Bounds {
        Bounds::with_margin(Vec2Fx::from_ints(100, 100), Fixed::ZERO)
    }

    #[test]
    fn layers_change_at_the_scheduled_age_and_only_once() {
        let mut w = BulletWorld::with_capacity(4);
        w.queue(BulletSpawn {
            layer_change: Some(LayerChange {
                at_age: 3,
                to: Layer(2),
            }),
            ..spawn_at(50, 50, 0)
        });
        w.queue(spawn_at(50, 50, 0));
        w.commit_spawns();
        let mut layers = vec![];
        for _ in 0..4 {
            w.update();
            layers.push(w.layers()[0].0);
        }
        assert_eq!(layers, vec![0, 0, 2, 2]);
        assert_eq!(w.layers()[1], Layer(0));
        assert_eq!(w.layer_change_in(0), None);
        assert_eq!(w.pending_changes, 0);
    }

    #[test]
    fn removing_a_projectile_drops_its_pending_change() {
        let mut w = BulletWorld::with_capacity(4);
        w.queue(BulletSpawn {
            layer_change: Some(LayerChange {
                at_age: 10,
                to: Layer(1),
            }),
            ..spawn_at(50, 50, 0)
        });
        w.commit_spawns();
        assert_eq!(w.layer_change_in(0), Some((10, Layer(1))));
        w.clear();
        assert_eq!(w.pending_changes, 0);
    }

    #[test]
    fn spawns_are_deferred_until_commit() {
        let mut w = BulletWorld::with_capacity(8);
        w.queue(spawn_at(1, 1, 0));
        assert_eq!(w.len(), 0);
        w.commit_spawns();
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn capacity_is_a_hard_budget() {
        let mut w = BulletWorld::with_capacity(4);
        for _ in 0..10 {
            w.queue(spawn_at(1, 1, 0));
        }
        w.commit_spawns();
        assert_eq!(w.len(), 4);
        assert_eq!(w.dropped_spawns(), 6);
    }

    #[test]
    fn ids_survive_swap_remove_and_go_stale() {
        let mut w = BulletWorld::with_capacity(8);
        for x in 0..3 {
            w.queue(spawn_at(x, 0, 0));
        }
        w.commit_spawns();
        let [a, b, c] = [w.ids()[0], w.ids()[1], w.ids()[2]];

        assert!(w.remove(a));
        // `c` was swapped into a's dense slot but still resolves to itself.
        assert_eq!(
            w.positions()[w.index_of(c).unwrap()],
            Vec2Fx::from_ints(2, 0)
        );
        assert!(w.contains(b));
        assert!(!w.contains(a));
        assert!(!w.remove(a));

        // Reusing the slot must not resurrect the old id.
        w.queue(spawn_at(9, 9, 0));
        w.commit_spawns();
        assert!(!w.contains(a));
        assert_eq!(w.len(), 3);
    }

    #[test]
    fn motion_and_cleanup() {
        let mut w = BulletWorld::with_capacity(8);
        w.queue(spawn_at(50, 50, 30)); // leaves after 2 ticks
        w.queue(BulletSpawn {
            lifetime: 3,
            ..spawn_at(50, 50, 0)
        });
        w.queue(spawn_at(50, 50, 0)); // immortal while in bounds
        w.commit_spawns();
        let mut alive = vec![];
        for _ in 0..4 {
            w.update();
            w.cleanup(&bounds());
            alive.push(w.len());
        }
        assert_eq!(alive, vec![3, 2, 1, 1]);
    }

    #[test]
    fn angular_motion_turns_velocity() {
        let mut w = BulletWorld::with_capacity(1);
        w.queue(BulletSpawn {
            angular_velocity: Angle::QUARTER,
            ..spawn_at(50, 50, 10)
        });
        w.commit_spawns();
        w.update();
        assert_eq!(w.velocities()[0], Vec2Fx::from_ints(0, 10));
        assert_eq!(w.positions()[0], Vec2Fx::from_ints(50, 60));
    }

    #[test]
    fn suspension_freezes_then_ramps_back_to_the_original_velocity() {
        let mut w = BulletWorld::with_capacity(4);
        w.queue(spawn_at(10, 10, 4)); // inside the field
        w.queue(spawn_at(90, 90, 4)); // outside it
        w.commit_spawns();
        let n = w.suspend_within(
            Vec2Fx::from_ints(10, 10),
            Fixed::from_int(20),
            crate::LayerMask::ALL,
            3,
            4,
        );
        assert_eq!(n, 1);

        let mut xs = vec![];
        for _ in 0..9 {
            w.update();
            xs.push(w.positions()[0].x.to_f32());
        }
        // 3 frozen ticks, ramp at 0, 1/4, 2/4, 3/4 speed, then full speed.
        assert_eq!(
            xs,
            vec![10.0, 10.0, 10.0, 10.0, 11.0, 13.0, 16.0, 20.0, 24.0]
        );
        assert_eq!(w.velocities()[0], Vec2Fx::from_ints(4, 0));
        assert_eq!(w.ages()[0], 6, "frozen ticks do not age a projectile");
        assert_eq!(w.positions()[1].x, Fixed::from_int(90 + 36));
    }

    #[test]
    fn marks_follow_their_projectile_through_removals() {
        let mut w = BulletWorld::with_capacity(4);
        for x in 0..3 {
            w.queue(spawn_at(x, 0, 0));
        }
        w.commit_spawns();
        let last = w.ids()[2];
        w.add_marks(2, 0b101);
        w.remove(w.ids()[0]);
        assert_eq!(w.marks()[w.index_of(last).unwrap()], 0b101);
    }

    #[test]
    fn steady_state_does_not_grow_storage() {
        let mut w = BulletWorld::with_capacity(64);
        for round in 0..100 {
            for x in 0..64 {
                w.queue(spawn_at(x, round % 50, 40));
            }
            w.commit_spawns();
            w.update();
            w.update();
            w.cleanup(&bounds());
        }
        assert_eq!(w.slots.len(), 64);
        assert_eq!(w.ids.capacity(), 64);
    }

    #[test]
    fn transforms_split_and_aim_once_due() {
        let mut w = BulletWorld::with_capacity(8);
        w.queue(BulletSpawn {
            transform: Some(Transform {
                at_age: 2,
                split: 3,
                spread: Angle::QUARTER,
                speed: Some(Fixed::from_int(2)),
                aim: TransformAim::Target(Angle::ZERO),
                sprite: Some(SpriteId(4)),
            }),
            ..spawn_at(50, 50, 1)
        });
        w.commit_spawns();
        w.update();
        w.apply_transforms(Vec2Fx::from_ints(52, 90));
        assert_eq!(w.len(), 1);
        w.update();
        w.apply_transforms(Vec2Fx::from_ints(52, 90));
        assert_eq!(w.len(), 3);
        assert_eq!(w.pending_transforms, 0);
        assert!(w.sprites().iter().all(|&s| s == SpriteId(4)));
        // The middle piece heads straight down at the target, at speed 2.
        let down = w
            .velocities()
            .iter()
            .filter(|v| v.x.abs() <= Fixed::from_raw(4));
        let v = *down.clone().next().unwrap();
        assert_eq!(down.count(), 1);
        assert!(v.y > Fixed::from_raw(Fixed::from_int(2).raw() - 8));
        w.update();
        w.apply_transforms(Vec2Fx::ZERO);
        assert_eq!(w.len(), 3, "pieces do not transform again");
    }
}
