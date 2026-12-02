//! Design and Animate modes, the chosen animation, the playhead and
//! playback (milestone 6 plan). All of it is workspace state: not saved
//! (except the chosen animation as `activeAnimation`) and not undoable.

use std::collections::HashMap;

use animate_format::LoopMode;

use super::{Tool, Workspace};
use crate::{keying::EditMode, model::*};

/// Frames per second when an animation sets none.
pub const DEFAULT_FPS: f32 = 60.0;

#[derive(Debug, Default)]
pub(crate) struct AnimateState {
    pub(crate) on: bool,
    /// The timeline shown (an animation of the active artboard).
    pub(crate) animation: Option<AnimationKey>,
    /// Seconds.
    pub(crate) time: f32,
    pub(crate) playing: bool,
    /// The animation last chosen per artboard, this session.
    last_used: HashMap<ArtboardKey, AnimationKey>,
}

impl Workspace {
    pub fn is_animate(&self) -> bool {
        self.anim.on
    }

    /// The chosen animation (Animate mode only).
    pub fn animation(&self) -> Option<AnimationKey> {
        self.anim
            .animation
            .filter(|&a| self.anim.on && self.editor.doc().is_live_animation(a))
    }

    /// The playhead, in seconds.
    pub fn time(&self) -> f32 {
        self.anim.time
    }

    pub fn is_playing(&self) -> bool {
        self.anim.playing
    }

    /// The chosen animation's frame rate.
    pub fn fps(&self) -> f32 {
        self.animation()
            .and_then(|a| self.editor.doc().animation(a))
            .and_then(|a| a.data.fps)
            .unwrap_or(DEFAULT_FPS)
    }

    pub fn duration(&self) -> f32 {
        self.animation()
            .and_then(|a| self.editor.doc().animation(a))
            .map_or(0.0, |a| a.data.duration)
    }

    /// `t` on the nearest frame, within the animation.
    pub fn snap_time(&self, t: f32) -> f32 {
        let fps = self.fps();
        ((t * fps).round() / fps).clamp(0.0, self.duration())
    }

    /// Enters or leaves Animate mode. Entering chooses the active
    /// artboard's animation; an artboard without one gets "Animation 1"
    /// (one undo step).
    pub fn set_animate(&mut self, on: bool) {
        self.pause();
        self.end_gestures();
        if on == self.anim.on {
            return;
        }
        self.anim.on = on;
        if on {
            self.tool = Tool::Select;
            self.pen = None;
            self.edit_path = None;
            self.hover = None;
            let doc = self.editor.doc();
            let active = doc
                .meta
                .active_artboard
                .filter(|&a| doc.artboard(a).is_some_and(|a| a.attached))
                .or_else(|| doc.artboards().next().map(|(k, _)| k));
            if let Some(artboard) = active {
                self.editor.meta_mut().active_artboard = Some(artboard);
                if self.editor.doc().artboards[artboard].animations.is_empty() {
                    let result = self.editor.apply("New animation", |tx| {
                        tx.add_animation(artboard, new_animation_data(tx.doc(), artboard))
                    });
                    if let Some(a) = self.report(result) {
                        self.anim.animation = Some(a);
                    }
                }
            }
        }
        self.changes.mode = true;
        self.mark_view_changed();
        self.sync_animate();
    }

    /// Shows another animation (Animate mode). Its artboard becomes the
    /// active one; a node selection in another artboard is cleared.
    pub fn choose_animation(&mut self, animation: AnimationKey) {
        if !self.anim.on || !self.editor.doc().is_live_animation(animation) {
            return;
        }
        self.pause();
        self.end_gestures();
        let artboard = self.editor.doc().animations[animation].artboard;
        let elsewhere = self.editor.selection().nodes.iter().any(|&n| {
            self.editor
                .doc()
                .node(n)
                .is_some_and(|n| n.artboard != artboard)
        });
        if elsewhere {
            self.editor.select(Default::default());
        }
        self.editor.meta_mut().active_artboard = Some(artboard);
        self.anim.animation = Some(animation);
        self.changes.mode = true;
        self.sync_animate();
    }

    /// Moves the playhead to `t` seconds, on a frame. Pauses playback.
    pub fn set_time(&mut self, t: f32) {
        self.pause();
        let t = if t.is_finite() {
            self.snap_time(t)
        } else {
            0.0
        };
        self.seek(t);
    }

    /// Moves the playhead by whole frames.
    pub fn step(&mut self, frames: i32) {
        self.pause();
        let fps = self.fps();
        let frame = (self.anim.time * fps).round() + frames as f32;
        self.set_time(frame / fps);
    }

    pub fn go_to_start(&mut self) {
        self.set_time(0.0);
    }

    pub fn go_to_end(&mut self) {
        let end = self.duration();
        self.set_time(end);
    }

    /// Starts playback from the playhead (from 0 when a one-shot animation
    /// is at its end).
    pub fn play(&mut self) {
        if self.anim.playing {
            return;
        }
        self.end_gestures();
        let Some(animation) = self.animation() else {
            return;
        };
        let data = &self.editor.doc().animations[animation].data;
        if data.loop_mode == LoopMode::OneShot && self.anim.time >= data.duration - 1e-6 {
            self.seek(0.0);
        }
        let artboard = self.editor.doc().animations[animation].artboard;
        if let Some(p) = self.editor.projection_mut(artboard) {
            p.play();
            self.anim.playing = p.is_playing();
        }
        self.changes.time = true;
        self.needs_render = true;
    }

    /// Stops playback; the playhead stays, rounded to a frame.
    pub fn pause(&mut self) {
        if !std::mem::take(&mut self.anim.playing) {
            return;
        }
        if let Some(p) = self.shown_projection() {
            self.editor.projection_mut(p).expect("shown").pause();
        }
        let t = self.snap_time(self.anim.time);
        self.seek(t);
        self.changes.time = true;
    }

    pub fn toggle_play(&mut self) {
        if self.anim.playing {
            self.pause();
        } else {
            self.play();
        }
    }

    /// Advances playback by `dt` seconds. Returns whether it is still
    /// playing (a one-shot animation stops at its end).
    pub fn advance(&mut self, dt: f32) -> bool {
        if !self.anim.playing {
            return false;
        }
        let Some(artboard) = self.shown_projection() else {
            self.anim.playing = false;
            self.changes.time = true;
            return false;
        };
        let p = self.editor.projection_mut(artboard).expect("shown");
        p.advance(dt);
        self.anim.time = p.time();
        if !p.is_playing() {
            self.anim.playing = false;
            self.anim.time = self.snap_time(self.anim.time);
            self.changes.time = true;
        }
        self.editor.set_mode(EditMode::Animate {
            animation: self.anim.animation,
            time: self.anim.time,
        });
        self.needs_render = true;
        self.timeline.dirty = true;
        self.anim.playing
    }

    /// The artboard whose projection shows the chosen animation.
    fn shown_projection(&self) -> Option<ArtboardKey> {
        let a = self.animation()?;
        let artboard = self.editor.doc().animation(a)?.artboard;
        self.editor
            .projection(artboard)
            .filter(|p| p.animation() == Some(a))
            .map(|_| artboard)
    }

    /// Sets the playhead and shows it.
    fn seek(&mut self, t: f32) {
        if self.anim.time != t {
            self.anim.time = t;
            self.changes.time = true;
        }
        self.sync_animate();
    }

    /// Keeps the chosen animation, the projections and the editor's mode in
    /// step with the document and the active artboard.
    pub(crate) fn sync_animate(&mut self) {
        let doc = self.editor.doc();
        if self.anim.on {
            let active = doc
                .meta
                .active_artboard
                .filter(|&a| doc.artboard(a).is_some_and(|a| a.attached));
            let valid = self.anim.animation.filter(|&a| {
                doc.is_live_animation(a) && Some(doc.animations[a].artboard) == active
            });
            let chosen = valid.or_else(|| {
                let artboard = active?;
                let list = &doc.artboards[artboard].animations;
                self.anim
                    .last_used
                    .get(&artboard)
                    .copied()
                    .filter(|a| list.contains(a))
                    .or(doc.meta.active_animation.filter(|a| list.contains(a)))
                    .or_else(|| list.first().copied())
            });
            if chosen != self.anim.animation {
                self.anim.animation = chosen;
                self.anim.playing = false;
                self.changes.mode = true;
            }
            if let Some(a) = chosen {
                let artboard = doc.animations[a].artboard;
                self.anim.last_used.insert(artboard, a);
                let d = doc.animations[a].data.duration;
                if self.anim.time > d {
                    self.anim.time = self.snap_time(d);
                    self.changes.time = true;
                }
                self.editor.meta_mut().active_animation = Some(a);
            }
        }

        // Projections: the chosen animation at the playhead, base values
        // everywhere else.
        let shown = self.animation().map(|a| {
            let artboard = self.editor.doc().animations[a].artboard;
            (artboard, a)
        });
        let artboards: Vec<ArtboardKey> = self.editor.doc().artboards().map(|(k, _)| k).collect();
        let time = self.anim.time;
        for artboard in artboards {
            let want = shown.filter(|s| s.0 == artboard).map(|s| s.1);
            let Some(p) = self.editor.projection(artboard) else {
                continue;
            };
            if p.animation() != want {
                self.editor.show_animation(artboard, want, time);
                self.needs_render = true;
            } else if want.is_some() && !self.anim.playing && p.time() != time {
                self.editor
                    .projection_mut(artboard)
                    .expect("listed")
                    .seek(time);
                self.needs_render = true;
            }
        }
        self.editor.set_mode(if self.anim.on {
            EditMode::Animate {
                animation: self.anim.animation,
                time,
            }
        } else {
            EditMode::Design
        });
        self.timeline.dirty = true;
        self.fit_timeline();
    }
}

/// "Animation N": 1 s, 60 fps, looping.
pub(crate) fn new_animation_data(doc: &Document, artboard: ArtboardKey) -> AnimationData {
    let names: Vec<&str> = doc.artboards[artboard]
        .animations
        .iter()
        .map(|&a| doc.animations[a].data.name.as_str())
        .collect();
    let name = (1..)
        .map(|n| format!("Animation {n}"))
        .find(|n| !names.contains(&n.as_str()))
        .expect("some name is free");
    AnimationData {
        id: String::new(),
        name,
        duration: 1.0,
        fps: Some(DEFAULT_FPS),
        loop_mode: LoopMode::Loop,
    }
}
