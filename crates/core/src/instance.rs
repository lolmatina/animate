//! A playing copy of an artboard.

use std::rc::Rc;

use crate::{
    Artboard, GradientStop, LoopMode, Mat2D, NodeId, NodeProp, Paint, PaintKind, Target, Value,
};

/// Emitted by [`Instance::advance`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackEvent {
    /// A one-shot animation reached its end and stopped.
    Complete,
    /// A looping animation wrapped, or a ping-pong animation reversed. At most
    /// one per call, however many times it happened.
    Loop,
}

/// Mutable per-instance state on top of a shared [`Artboard`] template.
///
/// All buffers are sized at creation; nothing allocates per frame.
pub struct Instance {
    artboard: Rc<Artboard>,

    /// Current property values, `props[NodeProp as usize][node]`.
    props: [Vec<f32>; NodeProp::COUNT],
    local_dirty: Vec<bool>,
    world_changed: Vec<bool>,
    world: Vec<Mat2D>,
    world_opacity: Vec<f32>,
    paints: Vec<Paint>,
    stops: Vec<GradientStop>,
    needs_redraw: bool,

    animation: Option<usize>,
    /// Position on the unfolded timeline: `0..duration`, or `0..2 * duration`
    /// for ping-pong (the second half plays backwards).
    phase: f32,
    playing: bool,
    cursors: Vec<u32>,
}

impl Instance {
    /// Creates an instance showing the first animation (if any) at time 0,
    /// paused.
    pub fn new(artboard: Rc<Artboard>) -> Self {
        let n = artboard.nodes.len();
        let max_tracks = artboard
            .animations
            .iter()
            .map(|a| a.tracks.len())
            .max()
            .unwrap_or(0);
        let mut instance = Self {
            props: artboard.nodes.props.clone(),
            local_dirty: vec![true; n],
            world_changed: vec![false; n],
            world: vec![Mat2D::IDENTITY; n],
            world_opacity: vec![1.0; n],
            paints: artboard.paints.clone(),
            stops: artboard.stops.clone(),
            needs_redraw: true,
            animation: None,
            phase: 0.0,
            playing: false,
            cursors: vec![0; max_tracks],
            artboard,
        };
        instance.set_animation(0);
        instance
    }

    pub fn artboard(&self) -> &Rc<Artboard> {
        &self.artboard
    }

    /// The template, for an editor patching base values in place. Clones it
    /// first if it is shared. Changes must keep its shape (node count, paint
    /// and stop ranges, animations and their tracks); call
    /// [`Instance::refresh`] afterwards.
    pub fn artboard_mut(&mut self) -> &mut Artboard {
        Rc::make_mut(&mut self.artboard)
    }

    /// Re-reads every base value from the template and re-applies the
    /// current animation at the current time, keeping the play state.
    pub fn refresh(&mut self) {
        let artboard = &self.artboard;
        for (current, base) in self.props.iter_mut().zip(&artboard.nodes.props) {
            current.copy_from_slice(base);
        }
        self.paints.copy_from_slice(&artboard.paints);
        self.stops.copy_from_slice(&artboard.stops);
        self.local_dirty.fill(true);
        self.needs_redraw = true;
        self.apply();
        self.update_world();
    }

    /// Switches to animation `index` at time 0, keeping the play state.
    /// Properties go back to their base values first, so nothing animated by
    /// the previous animation lingers. Out-of-range indices select nothing.
    pub fn set_animation(&mut self, index: usize) {
        let artboard = &self.artboard;
        for (current, base) in self.props.iter_mut().zip(&artboard.nodes.props) {
            current.copy_from_slice(base);
        }
        self.paints.copy_from_slice(&artboard.paints);
        self.stops.copy_from_slice(&artboard.stops);
        self.local_dirty.fill(true);
        self.needs_redraw = true;

        self.animation = (index < artboard.animations.len()).then_some(index);
        self.phase = 0.0;
        self.cursors.fill(0);
        self.apply();
        self.update_world();
    }

    pub fn animation(&self) -> Option<usize> {
        self.animation
    }

    pub fn play(&mut self) {
        self.playing = self.animation.is_some();
    }

    pub fn pause(&mut self) {
        self.playing = false;
    }

    /// Pauses and returns to time 0.
    pub fn stop(&mut self) {
        self.playing = false;
        self.seek(0.0);
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Jumps to `time` seconds, clamped to the animation, playing forwards.
    pub fn seek(&mut self, time: f32) {
        let duration = self.duration();
        self.phase = if time.is_nan() {
            0.0
        } else {
            time.clamp(0.0, duration)
        };
        self.apply();
        self.update_world();
    }

    /// Current time in seconds, within `0..=duration`.
    pub fn time(&self) -> f32 {
        let duration = self.duration();
        match self.loop_mode() {
            Some(LoopMode::PingPong) if self.phase > duration => 2.0 * duration - self.phase,
            _ => self.phase,
        }
    }

    /// Advances playback by `dt` seconds (ignored when paused or negative),
    /// then applies animated values and updates world transforms.
    pub fn advance(&mut self, dt: f32) -> Option<PlaybackEvent> {
        if !self.playing || dt.is_nan() || dt <= 0.0 {
            return None;
        }
        let duration = self.duration();
        let old = self.phase;
        let new = old + dt;
        let event = match self.loop_mode()? {
            LoopMode::OneShot if new >= duration => {
                self.phase = duration;
                self.playing = false;
                Some(PlaybackEvent::Complete)
            }
            LoopMode::OneShot => {
                self.phase = new;
                None
            }
            // Zero-length looping animations stay at 0 without events.
            LoopMode::Loop | LoopMode::PingPong if duration <= 0.0 => None,
            LoopMode::Loop => {
                self.phase = new.rem_euclid(duration);
                (new >= duration).then_some(PlaybackEvent::Loop)
            }
            LoopMode::PingPong => {
                self.phase = new.rem_euclid(2.0 * duration);
                // Each multiple of `duration` crossed is a reversal.
                let reversed = (new / duration).floor() > (old / duration).floor();
                reversed.then_some(PlaybackEvent::Loop)
            }
        };
        self.apply();
        self.update_world();
        event
    }

    /// True when something changed since the last [`Instance::clear_redraw`].
    pub fn needs_redraw(&self) -> bool {
        self.needs_redraw
    }

    pub fn clear_redraw(&mut self) {
        self.needs_redraw = false;
    }

    pub fn prop(&self, node: NodeId, prop: NodeProp) -> f32 {
        self.props[prop as usize][node.index()]
    }

    pub fn world_transform(&self, node: NodeId) -> Mat2D {
        self.world[node.index()]
    }

    /// The node's opacity times its ancestors'. Renderers decide between
    /// layers and multiplied opacity from this and the hierarchy.
    pub fn world_opacity(&self, node: NodeId) -> f32 {
        self.world_opacity[node.index()]
    }

    /// Current paints, same indices as [`Artboard::paints`].
    pub fn paints(&self) -> &[Paint] {
        &self.paints
    }

    /// Current gradient stops, same indices as [`Artboard::stops`].
    pub fn stops(&self) -> &[GradientStop] {
        &self.stops
    }

    fn duration(&self) -> f32 {
        self.animation
            .map_or(0.0, |i| self.artboard.animations[i].duration)
    }

    fn loop_mode(&self) -> Option<LoopMode> {
        self.animation
            .map(|i| self.artboard.animations[i].loop_mode)
    }

    /// Writes every track's value at the current time.
    fn apply(&mut self) {
        let Some(index) = self.animation else {
            return;
        };
        let time = self.time();
        let artboard = Rc::clone(&self.artboard);
        let animation = &artboard.animations[index];
        for (track, cursor) in animation.tracks.iter().zip(&mut self.cursors) {
            match (track.target, track.sample(time, cursor, &artboard.curves)) {
                (Target::Node(node, prop), Value::Number(v)) => {
                    let v = if prop == NodeProp::Opacity {
                        v.clamp(0.0, 1.0)
                    } else {
                        v
                    };
                    let slot = &mut self.props[prop as usize][node.index()];
                    if *slot != v {
                        *slot = v;
                        self.local_dirty[node.index()] = true;
                    }
                }
                (Target::PaintColor(paint), Value::Color(c)) => {
                    if let PaintKind::Solid(slot) = &mut self.paints[paint as usize].kind {
                        self.needs_redraw |= *slot != c;
                        *slot = c;
                    }
                }
                (Target::StrokeWidth(paint), Value::Number(v)) => {
                    if let Some(stroke) = &mut self.paints[paint as usize].stroke {
                        let v = v.max(0.0);
                        self.needs_redraw |= stroke.width != v;
                        stroke.width = v;
                    }
                }
                (Target::StopColor(stop), Value::Color(c)) => {
                    let slot = &mut self.stops[stop as usize].color;
                    self.needs_redraw |= *slot != c;
                    *slot = c;
                }
                (Target::StopOffset(stop), Value::Number(v)) => {
                    let v = v.clamp(0.0, 1.0);
                    let slot = &mut self.stops[stop as usize].offset;
                    self.needs_redraw |= *slot != v;
                    *slot = v;
                }
                // The loader guarantees value types match their targets.
                _ => {}
            }
        }
    }

    /// Recomputes world transforms and opacities for dirty subtrees, in one
    /// pre-order pass.
    fn update_world(&mut self) {
        let [
            x,
            y,
            rotation,
            scale_x,
            scale_y,
            origin_x,
            origin_y,
            opacity,
        ] = &self.props;
        for (i, parent) in self.artboard.nodes.parent.iter().enumerate() {
            let parent = parent.map(NodeId::index);
            let changed = self.local_dirty[i] || parent.is_some_and(|p| self.world_changed[p]);
            self.world_changed[i] = changed;
            if !changed {
                continue;
            }
            self.local_dirty[i] = false;
            self.needs_redraw = true;
            let local = Mat2D::compose(
                x[i],
                y[i],
                rotation[i].to_radians(),
                scale_x[i],
                scale_y[i],
                origin_x[i],
                origin_y[i],
            );
            let (parent_world, parent_opacity) = parent.map_or((Mat2D::IDENTITY, 1.0), |p| {
                (self.world[p], self.world_opacity[p])
            });
            self.world[i] = parent_world * local;
            self.world_opacity[i] = parent_opacity * opacity[i];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load_json;

    fn instance(loop_mode: &str) -> Instance {
        let json = format!(
            r#"{{ "version": 1, "artboards": [{{
                "id": "ab", "name": "A", "width": 100, "height": 100,
                "nodes": [
                    {{ "id": "g", "type": "group", "transform": {{ "x": 10 }} }},
                    {{ "id": "r", "type": "rect", "parent": "g", "w": 4, "h": 4 }}
                ],
                "animations": [{{ "id": "a", "name": "a", "duration": 1, "loop": "{loop_mode}",
                    "tracks": [{{ "node": "r", "prop": "x", "keys": [
                        {{ "t": 0, "v": 0 }}, {{ "t": 1, "v": 100 }}
                    ] }}] }}]
            }}] }}"#
        );
        let doc = load_json(&json).unwrap();
        Instance::new(Rc::clone(&doc.artboards[0]))
    }

    fn rect_x(instance: &Instance) -> f32 {
        instance.prop(NodeId(1), NodeProp::X)
    }

    #[test]
    fn one_shot_completes_and_holds() {
        let mut inst = instance("oneShot");
        inst.play();
        assert_eq!(inst.advance(0.25), None);
        assert_eq!(rect_x(&inst), 25.0);
        assert_eq!(inst.advance(5.0), Some(PlaybackEvent::Complete));
        assert_eq!(rect_x(&inst), 100.0);
        assert!(!inst.is_playing());
        assert_eq!(inst.advance(0.1), None);
    }

    #[test]
    fn loop_wraps_once_per_call() {
        let mut inst = instance("loop");
        inst.play();
        assert_eq!(inst.advance(0.75), None);
        assert_eq!(inst.advance(0.5), Some(PlaybackEvent::Loop));
        assert!((inst.time() - 0.25).abs() < 1e-5);
        // Several wraps in one call: still one event.
        assert_eq!(inst.advance(3.5), Some(PlaybackEvent::Loop));
        assert!((inst.time() - 0.75).abs() < 1e-4);
    }

    #[test]
    fn ping_pong_reverses() {
        let mut inst = instance("pingPong");
        inst.play();
        assert_eq!(inst.advance(0.75), None);
        assert_eq!(inst.advance(0.5), Some(PlaybackEvent::Loop));
        assert!((inst.time() - 0.75).abs() < 1e-5); // going back
        assert!((rect_x(&inst) - 75.0).abs() < 1e-3);
        assert_eq!(inst.advance(0.5), None);
        assert!((inst.time() - 0.25).abs() < 1e-5);
        assert_eq!(inst.advance(0.5), Some(PlaybackEvent::Loop)); // forwards again
        assert!((inst.time() - 0.25).abs() < 1e-5);
    }

    #[test]
    fn paused_instances_do_not_move() {
        let mut inst = instance("loop");
        assert_eq!(inst.advance(0.5), None);
        assert_eq!(inst.time(), 0.0);
        inst.play();
        inst.advance(0.5);
        inst.pause();
        inst.advance(0.2);
        assert_eq!(inst.time(), 0.5);
        inst.stop();
        assert_eq!(inst.time(), 0.0);
        assert_eq!(rect_x(&inst), 0.0);
    }

    #[test]
    fn world_transforms_follow_parents() {
        let mut inst = instance("oneShot");
        inst.seek(0.5);
        let world = inst.world_transform(NodeId(1));
        assert_eq!(world.transform_point(0.0, 0.0), (60.0, 0.0));
    }

    #[test]
    fn redraw_only_when_something_changed() {
        let mut inst = instance("oneShot");
        assert!(inst.needs_redraw());
        inst.clear_redraw();
        inst.seek(0.0);
        assert!(!inst.needs_redraw());
        inst.seek(0.5);
        assert!(inst.needs_redraw());
    }

    #[test]
    fn refresh_applies_patched_base_values() {
        let mut inst = instance("oneShot");
        inst.seek(0.5);
        // The group's x is not animated; the rect's x is.
        inst.artboard_mut().nodes.props[NodeProp::X as usize][0] = 20.0;
        inst.artboard_mut().nodes.props[NodeProp::Y as usize][1] = 7.0;
        inst.refresh();
        assert_eq!(inst.time(), 0.5);
        assert_eq!(rect_x(&inst), 50.0);
        let world = inst.world_transform(NodeId(1));
        assert_eq!(world.transform_point(0.0, 0.0), (70.0, 7.0));
    }

    #[test]
    fn set_animation_resets_values() {
        let mut inst = instance("oneShot");
        inst.seek(0.5);
        inst.set_animation(99);
        assert_eq!(inst.animation(), None);
        assert_eq!(rect_x(&inst), 0.0);
        inst.play();
        assert!(!inst.is_playing());
    }
}
