//! 그룹과 사각형(docs/skin-format.md 7.9절, 10.1절 `rect`).

use super::{Compiler, Props, is_motion_child, parse_color};
use crate::model::*;
use crate::tree::{Node, Prop};

const WHITE: [f32; 4] = [1.0; 4];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

impl Compiler<'_> {
    pub(super) fn group(&mut self, node: &Node, props: &mut Props<'_>) -> Option<GroupPart> {
        if self.group_depth == MAX_GROUP_DEPTH {
            self.error(
                node.loc,
                format!("groups can be nested at most {MAX_GROUP_DEPTH} deep"),
            );
            return None;
        }
        for name in ["blend", "fit"] {
            if let Some(prop) = props.take(name) {
                self.error(prop.loc, format!("group takes no {name}"));
            }
        }
        let motion = self.motion(node, props);
        let clip_radius = self.group_clip(node);

        let outer_parts = std::mem::take(&mut self.skin.parts);
        self.group_depth += 1;
        self.clip_depth += usize::from(clip_radius.is_some());
        for child in &node.children {
            if !is_motion_child(child) && child.name != "clip" {
                self.part(child);
            }
        }
        self.clip_depth -= usize::from(clip_radius.is_some());
        self.group_depth -= 1;
        let children = std::mem::replace(&mut self.skin.parts, outer_parts);
        Some(GroupPart {
            motion: motion?,
            clip_radius,
            children,
        })
    }

    /// `clip` 자식의 모서리 반지름. `clip`이 없으면 `None`.
    fn group_clip(&mut self, node: &Node) -> Option<f32> {
        let mut clips = node.children.iter().filter(|child| child.name == "clip");
        let clip = clips.next()?;
        if let Some(extra) = clips.next() {
            self.error(extra.loc, "group takes one clip");
        }
        self.reject_children(clip);
        let mut props = Props::new(clip);
        let radius = self.length(props.take("radius"));
        props.finish(&mut self.errors);
        if self.clip_depth == MAX_CLIP_DEPTH {
            self.error(
                clip.loc,
                format!("clips can be nested at most {MAX_CLIP_DEPTH} deep"),
            );
        }
        self.clip_count += 1;
        if self.clip_count > MAX_CLIP_GROUPS {
            self.error(
                clip.loc,
                format!("a skin can have at most {MAX_CLIP_GROUPS} clips"),
            );
        }
        Some(radius.unwrap_or(0.0))
    }

    pub(super) fn rect(&mut self, node: &Node, props: &mut Props<'_>) -> Option<RectPart> {
        self.check_children(node, &[]);
        self.rect_count += 1;
        if self.rect_count > MAX_RECT_PARTS {
            self.error(
                node.loc,
                format!("a skin can have at most {MAX_RECT_PARTS} rects"),
            );
        }
        if let Some(prop) = props.take("fit") {
            self.error(prop.loc, "rect takes no fit");
        }
        let fill = self.shape_color(props.take("fill")).unwrap_or(WHITE);
        let fill_to = self.shape_color(props.take("fill-to"));
        let fill_angle = props.take("fill-angle");
        self.requires(fill_angle, "fill-to", fill_to.is_some());
        let radius = self.length(props.take("radius")).unwrap_or(0.0);
        let border_width = self.length(props.take("border-width"));
        let border_color = props.take("border-color");
        self.requires(border_color, "border-width", border_width.is_some());
        let border_color = self.shape_color(border_color).unwrap_or(WHITE);
        let shadow = self.shadow(props);
        let fill_angle_deg = fill_angle.and_then(|prop| self.num(prop)).unwrap_or(0.0);
        let motion = self.motion(node, props)?;
        Some(RectPart {
            motion,
            fill,
            fill_to: fill_to.unwrap_or(fill),
            fill_angle_deg,
            radius,
            border_width: border_width.unwrap_or(0.0),
            border_color,
            shadow,
        })
    }

    fn shadow(&mut self, props: &mut Props<'_>) -> Option<RectShadow> {
        let size = self.length(props.take("shadow-size"));
        let color = props.take("shadow-color");
        let offset = ["shadow-x", "shadow-y"].map(|name| props.take(name));
        for prop in [color, offset[0], offset[1]] {
            self.requires(prop, "shadow-size", size.is_some());
        }
        let color = self.shape_color(color).unwrap_or(BLACK);
        let offset = offset.map(|prop| prop.and_then(|prop| self.num(prop)).unwrap_or(0.0));
        Some(RectShadow {
            color,
            size: size?,
            offset,
        })
    }

    /// 짝이 되는 속성 없이는 아무 일도 하지 않는 속성을 거절한다.
    fn requires(&mut self, prop: Option<&Prop>, partner: &str, has_partner: bool) {
        if let Some(prop) = prop
            && !has_partner
        {
            self.error(prop.loc, format!("{} needs {partner}", prop.name));
        }
    }

    fn shape_color(&mut self, prop: Option<&Prop>) -> Option<[f32; 4]> {
        let prop = prop?;
        let color = self.text(prop).and_then(parse_color);
        if color.is_none() {
            self.error(
                prop.loc,
                format!("{} must be \"#rrggbb\" or \"#rrggbbaa\"", prop.name),
            );
        }
        color
    }

    fn length(&mut self, prop: Option<&Prop>) -> Option<f32> {
        let prop = prop?;
        let length = self.num(prop)?;
        if length < 0.0 {
            self.error(prop.loc, format!("'{}' must not be negative", prop.name));
            return None;
        }
        Some(length)
    }
}
