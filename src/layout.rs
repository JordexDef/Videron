//! Fixed-step force layout for a flat note scene. Call wake after a topology
//! change and stop before a manual gesture, restoring history or leaving the map.
//! Only positions change. The caller owns persistence and the undo boundary.
use crate::{Node, Pos, Scene, Shape, p};
use std::collections::BTreeMap;
use std::sync::LazyLock;

const MAX_STEPS: u16 = 720;
const MAX_TRAVEL: f32 = 22.;
const STANDARD_RADIUS: f32 = 36.;
const EMPTY: usize = usize::MAX;

#[derive(Default, Clone)]
struct Body {
    /// Zero for pins, grid seats and grouped frames.
    inverse_mass: f32,
    velocity: Pos,
    before: Pos,
    rest: Pos,
    cell: (i32, i32),
    next: usize,
}
struct Spring {
    a: usize,
    b: usize,
    strength: f32,
    limit: f32,
    gap: f32,
}
struct Cluster {
    members: Vec<usize>,
    extent: f32,
}

#[derive(Default)]
pub struct Layout {
    bodies: Vec<Body>,
    springs: Vec<Spring>,
    clusters: Vec<Cluster>,
    heads: Vec<usize>,
    cell_size: f32,
    ticks: f32,
    remaining: u16,
    quiet: u8,
}

fn gap(a: &Node, b: &Node) -> f32 {
    6. + 0.14 * a.r.min(b.r)
}

// Keep short links linear. Beyond the knee the slope falls continuously
// towards zero, so two long links no longer pull at an identical hard cap.
fn pull(linear: f32, limit: f32) -> f32 {
    let knee = 0.55 * limit;
    if linear <= knee {
        return linear;
    }
    let width = limit - knee;
    limit - width * width / (linear - knee + width)
}

impl Layout {
    /// Resolve all indices once per gesture. Edges between branches have a
    /// separate, lower force budget; a hub cannot multiply its pull by degree.
    pub fn wake(&mut self, scene: &Scene) {
        self.stop();
        let nodes = &scene.nodes;
        self.bodies.clear();
        self.springs.clear();
        self.clusters.clear();
        if nodes.len() < 2 || nodes.iter().all(|n| n.pinned) {
            return;
        }
        self.cell_size = nodes
            .iter()
            .map(|n| 2. * n.r + gap(n, n))
            .fold(40., f32::max);
        self.heads
            .resize((2 * nodes.len()).next_power_of_two(), EMPTY);

        let mut degree = vec![[0f32; 2]; nodes.len()];
        for e in &scene.links {
            if e.a == e.b || e.a >= nodes.len() || e.b >= nodes.len() {
                continue;
            }
            let (a, b) = (&nodes[e.a], &nodes[e.b]);
            let external = a.group != b.group;
            let (strength, limit, extra) = if external {
                (0.004, 0.55, 26.)
            } else {
                (0.021, 8., 4.)
            };
            // A tag suggests proximity. A deliberate link takes precedence
            // when the same pair also shares a tag (see edges()).
            let (weight, spacing) = if e.manual { (1., 0.) } else { (0.4, 18.) };
            // Count each spring by its relative natural frequency (sqrt of
            // stiffness). A full unit of inertia per weak tag leaves a dense
            // cluster creeping around its anchor long after a drag.
            let load = f32::sqrt(weight);
            degree[e.a][external as usize] += load;
            degree[e.b][external as usize] += load;
            self.springs.push(Spring {
                a: e.a,
                b: e.b,
                strength: strength * weight,
                limit: limit * weight,
                gap: gap(a, b) + extra + spacing,
            });
        }
        // Give hubs inertia instead of weakening every leaf attached to a
        // busy hub. Large symbols also travel less than ordinary notes.
        self.bodies.resize(nodes.len(), Body::default());
        for ((body, n), [local, external]) in self.bodies.iter_mut().zip(nodes).zip(degree) {
            if !n.pinned && !scene.locked.contains_key(&n.id) {
                let load = (local * 0.5).max(external).max(1.);
                body.inverse_mass = STANDARD_RADIUS / (load * n.r.max(STANDARD_RADIUS));
            }
        }
        // A folder is a map, not an implicit link between all its notes.
        // Only large tags use a shared centre, local to each branch.
        for tag in scene.tag_sets.iter().filter(|t| t.len() > 6) {
            let mut local = BTreeMap::new();
            for &i in tag {
                if let Some(n) = nodes.get(i) {
                    local
                        .entry(n.group.as_deref())
                        .or_insert_with(Vec::new)
                        .push(i)
                }
            }
            for members in local.into_values() {
                self.cluster(nodes, members)
            }
        }
        self.remaining = MAX_STEPS;
    }

    fn cluster(&mut self, nodes: &[Node], members: Vec<usize>) {
        if members.len() < 2 {
            return;
        }
        let area = members
            .iter()
            .map(|&i| {
                let n = &nodes[i];
                (n.r + 0.5 * gap(n, n)).powi(2)
            })
            .sum::<f32>();
        self.clusters.push(Cluster {
            members,
            extent: area.sqrt() * 1.2,
        });
    }

    pub fn stop(&mut self) {
        self.remaining = 0;
        self.ticks = 0.;
        self.quiet = 0;
    }
    pub fn active(&self) -> bool {
        self.remaining > 0
    }

    /// Returns whether another frame is needed. A slow/suspended window
    /// never runs a backlog of old frames. Duration is measured in seconds.
    pub fn step(&mut self, scene: &mut Scene, dt_seconds: f32) -> bool {
        if scene.active() || self.bodies.len() != scene.nodes.len() {
            self.stop();
        }
        if !self.active() || !dt_seconds.is_finite() || dt_seconds <= 0. {
            return self.active();
        }
        self.ticks += (dt_seconds * 60.).min(2.);
        while self.active() && self.ticks >= 1. {
            self.ticks -= 1.;
            self.tick(&mut scene.nodes);
        }
        self.active()
    }

    fn tick(&mut self, nodes: &mut [Node]) {
        for spring in &self.springs {
            let (a, b) = (&nodes[spring.a], &nodes[spring.b]);
            let (ia, ib) = (spring.a, spring.b);
            let (ma, mb) = (self.bodies[ia].inverse_mass, self.bodies[ib].inverse_mass);
            if ma + mb == 0. {
                continue;
            }
            let delta = b.pos - a.pos;
            let d = delta.norm2().sqrt();
            if d <= spring.gap {
                continue;
            }
            let dir = delta * (1. / d);
            let extension = d - edge_radius(a, dir) - edge_radius(b, dir * (-1.)) - spring.gap;
            if extension <= 0.15 {
                continue;
            }
            let force = dir * pull(extension * spring.strength, spring.limit);
            self.bodies[ia].velocity = self.bodies[ia].velocity + force * ma;
            self.bodies[ib].velocity = self.bodies[ib].velocity - force * mb;
        }
        for group in &self.clusters {
            let share = 1. / group.members.len() as f32;
            let center = group
                .members
                .iter()
                .fold(Pos::default(), |c, &i| c + nodes[i].pos)
                * share;
            let mut total = Pos::default();
            for &i in &group.members {
                let delta = center - nodes[i].pos;
                let d = delta.norm2().sqrt();
                let extension = d + nodes[i].r - group.extent;
                if d <= 0.0001 || extension <= 0. {
                    continue;
                }
                let force = delta * (pull(extension * 0.0035, 1.2) / d);
                total = total + force;
                let b = &mut self.bodies[i];
                b.velocity = b.velocity + force * b.inverse_mass;
            }
            // Cancel net force from asymmetric distances to the centre.
            // A pinned member absorbs its share instead of moving.
            let reaction = total * share;
            for &i in &group.members {
                let b = &mut self.bodies[i];
                b.velocity = b.velocity - reaction * b.inverse_mass;
            }
        }
        for (n, b) in nodes.iter_mut().zip(&mut self.bodies) {
            b.before = n.pos;
            b.velocity = b.velocity * 0.76;
            n.pos = n.pos + b.velocity;
        }
        for _ in 0..4 {
            if self.relax(nodes) < 0.3 {
                break;
            }
        }

        // Scale the whole displacement field together instead of clipping the
        // two ends differently, preserving momentum even in a dense contact.
        let max_sq = nodes
            .iter()
            .zip(&self.bodies)
            .map(|(n, b)| (n.pos - b.before).norm2())
            .fold(0., f32::max);
        if max_sq > MAX_TRAVEL * MAX_TRAVEL {
            let scale = MAX_TRAVEL / max_sq.sqrt();
            for (n, b) in nodes.iter_mut().zip(&mut self.bodies) {
                n.pos = b.before + (n.pos - b.before) * scale;
                b.velocity = b.velocity * scale;
            }
        }

        // Test a window of motion, not just the last frame: a slowly drifting
        // pair is still moving, a cluster oscillating by a fraction of a pixel is at rest.
        let mut movement = 0f32;
        for (n, b) in nodes.iter().zip(&mut self.bodies) {
            if self.quiet == 0 {
                b.rest = b.before
            }
            let delta = n.pos - b.rest;
            movement = movement.max(delta.x.abs()).max(delta.y.abs());
        }
        self.quiet = if movement < 0.35 { self.quiet + 1 } else { 0 };
        self.remaining -= 1;
        if self.quiet >= 16 || self.remaining == 0 {
            self.stop()
        }
    }

    /// Sparse spatial hash with linked buckets. The largest possible contact
    /// fits inside a cell width. Only previously visited notes are considered.
    fn relax(&mut self, nodes: &mut [Node]) -> f32 {
        self.heads.fill(EMPTY);
        let mask = self.heads.len() - 1;
        let key = |x: i32, y: i32| {
            ((x as usize).wrapping_mul(73856093) ^ (y as usize).wrapping_mul(19349663)) & mask
        };
        let mut worst = 0f32;
        for i in 0..nodes.len() {
            let (prev, rest) = nodes.split_at_mut(i);
            let a = &mut rest[0];
            let (before, bodies) = self.bodies.split_at_mut(i);
            let body = &mut bodies[0];
            let x = (a.pos.x / self.cell_size).floor() as i32;
            let y = (a.pos.y / self.cell_size).floor() as i32;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    let cell = (x.wrapping_add(dx), y.wrapping_add(dy));
                    let mut idx = self.heads[key(cell.0, cell.1)];
                    while idx != EMPTY {
                        let j = idx;
                        let other = &mut before[j];
                        idx = other.next;
                        if other.cell != cell {
                            continue;
                        }
                        let b = &mut prev[j];
                        let sum = body.inverse_mass + other.inverse_mass;
                        if sum == 0. {
                            continue;
                        }
                        let Some((normal, overlap)) = contact(a, b, i, j) else {
                            continue;
                        };
                        if overlap < 0.04 {
                            continue;
                        }
                        worst = worst.max(overlap);
                        // Contacts use the same masses as the springs.
                        // Anchors have zero inverse mass and stay put.
                        let correction = normal * (overlap / sum);
                        let speed = (body.velocity - other.velocity).dot(normal).max(0.);
                        let impulse = normal * (speed / sum);
                        a.pos = a.pos - correction * body.inverse_mass;
                        body.velocity = body.velocity - impulse * body.inverse_mass;
                        b.pos = b.pos + correction * other.inverse_mass;
                        other.velocity = other.velocity + impulse * other.inverse_mass;
                    }
                }
            }
            body.cell = (x, y);
            body.next = std::mem::replace(&mut self.heads[key(x, y)], i);
        }
        worst
    }
}

// Constant unit outlines match the vertex order used by the GPUI renderer.
struct Outline {
    vertices: Vec<Pos>,
    normals: Vec<Pos>,
    apothem: f32,
}
impl Outline {
    fn new(shape: Shape) -> Self {
        let vertices: Vec<_> = shape.vertices().collect();
        let normals: Vec<_> = vertices
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let sum = v + vertices[(i + 1) % vertices.len()];
                sum * (1. / sum.norm2().sqrt())
            })
            .collect();
        let apothem = if vertices.is_empty() {
            1.
        } else {
            vertices[0].dot(normals[0])
        };
        Self {
            vertices,
            normals,
            apothem,
        }
    }
    fn support(&self, axis: Pos) -> f32 {
        if self.vertices.is_empty() {
            1.
        } else {
            self.vertices
                .iter()
                .map(|v| v.dot(axis))
                .fold(f32::NEG_INFINITY, f32::max)
        }
    }
}

fn outline(shape: Shape) -> &'static Outline {
    use Shape::*;
    static OUTLINES: LazyLock<[Outline; 6]> =
        LazyLock::new(|| [Circle, Square, Diamond, Triangle, Pentagon, Hexagon].map(Outline::new));
    &OUTLINES[shape as usize]
}

fn edge_radius(node: &Node, direction: Pos) -> f32 {
    if node.shape == Shape::Circle {
        return node.r;
    }
    let shape = outline(node.shape);
    let projection = shape
        .normals
        .iter()
        .map(|n| n.dot(direction))
        .fold(0., f32::max);
    node.r * shape.apothem / projection.max(1e-9)
}

fn contact(a: &Node, b: &Node, i: usize, j: usize) -> Option<(Pos, f32)> {
    let delta = b.pos - a.pos;
    let padding = gap(a, b);
    let reach = a.r + b.r + padding;
    let sq = delta.norm2();
    if sq >= reach * reach {
        return None;
    }
    if a.shape == Shape::Circle && b.shape == Shape::Circle {
        let d = sq.sqrt();
        let normal = if d > 0.0001 {
            delta * (1. / d)
        } else {
            // A stable direction for coincident centres, including at the origin.
            let angle = i as f32 * 2.39996 + j as f32 * 4.13;
            p(angle.cos(), angle.sin())
        };
        return Some((normal, reach - d));
    }

    // Separating-axis contact. Test the faces of BOTH shapes; for a curved
    // corner also test the axis from the circle to the closest polygon vertex.
    let left = outline(a.shape);
    let right = outline(b.shape);
    let mut best = (Pos::default(), f32::INFINITY);
    let mut test = |axis: Pos| {
        let reverse = axis * (-1.);
        let proj = delta.dot(axis);
        let forward = a.r * left.support(axis) + b.r * right.support(reverse) - proj + padding;
        let backward = a.r * left.support(reverse) + b.r * right.support(axis) + proj + padding;
        let depth = forward.min(backward);
        if depth <= 0. {
            return None;
        }
        if depth < best.1 {
            best = (if forward <= backward { axis } else { reverse }, depth)
        }
        Some(())
    };
    for &axis in left.normals.iter().chain(&right.normals) {
        test(axis)?
    }
    if a.shape == Shape::Circle || b.shape == Shape::Circle {
        let (poly, circle) = if a.shape == Shape::Circle {
            (b, a)
        } else {
            (a, b)
        };
        let closest = outline(poly.shape)
            .vertices
            .iter()
            .map(|&v| poly.pos - circle.pos + v * poly.r)
            .min_by(|x, y| x.norm2().total_cmp(&y.norm2()))?;
        let length = closest.norm2().sqrt();
        if length > 1e-7 {
            test(closest * (1. / length))?
        }
    }
    Some(best)
}
