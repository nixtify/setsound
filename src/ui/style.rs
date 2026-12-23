//! The style sheet, written from the theme so that shape and size follow it as well.

use super::{
    player::THUMB,
    window::{COMES, GOES},
};
use crate::theme::Theme;

/// Size of ordinary text at 100%. The interface only takes sizes at which this is a whole number of pixels.
pub const BODY: f32 = 14.0;

pub fn sheet(theme: &Theme, scale: f32) -> String {
    let p = &theme.palette;
    let px = |value: f32| format!("{}px", (value * scale).round().max(1.0));
    let radius = |value: f32| format!("{}px", (value * scale * theme.corners).round());
    // Fully round shapes turn square together with everything else.
    let pill = |size: f32| format!("{}px", (size * scale * theme.corners.min(1.0)).round());
    let card_border = if theme.borders { p.outline.to_string() } else { "transparent".into() };
    let speed = if theme.animations { "120ms ease-out" } else { "0ms" };
    // Goes a little too far and comes back.
    let playful = if theme.animations { "260ms cubic-bezier(0.3, 1.8, 0.5, 1)" } else { "0ms" };
    let (comes, goes) = if theme.animations { (COMES, GOES) } else { (0, 0) };
    let font =
        theme.font.as_ref().map(|name| format!("font-family: \"{name}\", sans-serif;")).unwrap_or_default();

    format!(
        r#"
window.tool {{ background: transparent; color: {on_surface}; font-size: {body}; {font} }}
window.tool.plain {{ background: {surface}; }}
.tool label, .tool image {{ -gtk-icon-shadow: none; text-shadow: none; }}
.scrim {{ background: rgba(0, 0, 0, 0.45); }}

/* Coming and going. The rules without .open describe the window that leaves. */
.overlay .scrim, .overlay .panel {{ opacity: 0; transition: opacity {goes}ms ease-in, transform {goes}ms ease-in; }}
.overlay.scales .panel {{ transform: scale(0.95); }}
.overlay.slides .panel {{ transform: translateY(-{space_xl}); }}
.overlay.stands .scrim, .overlay.stands .panel {{ transition: none; }}
.overlay.open .scrim, .overlay.open .panel {{
  opacity: 1; transform: none; transition: opacity {comes}ms ease-out, transform {comes}ms cubic-bezier(0.2, 0.9, 0.3, 1);
}}
.overlay.open.stands .scrim, .overlay.open.stands .panel {{ transition: none; }}

.panel {{ background: {surface}; border: 1px solid {outline}; border-radius: {r_panel}; }}
.plain .panel {{ border: none; border-radius: 0; }}
.bar {{ background: {low}; border-bottom: 1px solid {outline}; padding: {space_s} {space_m}; }}
.overlay .bar {{ border-radius: {r_panel_inner} {r_panel_inner} 0 0; }}
.page {{ padding: {space_page}; }}
.page.settings {{ padding-bottom: {space_m}; }}
.status {{ background: {low}; border-top: 1px solid {outline}; padding: {space_m} {space_l}; }}

.brand {{ font-size: {header}; padding: 0 {space_s}; font-weight: 700; }}
.dim {{ color: {variant}; }}
.caption {{ font-size: {caption}; color: {variant}; }}
.section {{ font-size: {caption}; font-weight: 600; color: {variant}; }}
.bad {{ color: {error}; }}

.card {{ background: {container}; border: 1px solid {card_border}; border-radius: {r_xl}; padding: {card}; }}
/* The rows keep their distance themselves, so that the bar for scrolling stands at the edge. */
.card.list {{ padding: {space_xs} 0; }}
separator {{ background: {outline}; min-height: 1px; }}
.card separator {{ margin: {space_m} 0; }}

button {{
  background: {container}; color: {on_surface}; border: 1px solid {outline}; border-radius: {r_md};
  min-height: {control}; min-width: 0; padding: 0 {space_m};
  box-shadow: none; outline: none; font-weight: 500;
  transition: background {speed}, color {speed}, border-color {speed};
}}
button:hover {{ background: {hover}; color: {on_hover}; border-color: transparent; }}
button:active, button:checked {{ background: {primary}; color: {on_primary}; border-color: {primary}; }}
button:focus-visible {{ outline: 2px solid {secondary}; outline-offset: 1px; }}
button:disabled {{ opacity: 0.5; }}
.card button {{ background: {surface}; }}
.card button:hover {{ background: {hover}; color: {on_hover}; }}
.card button:active, .card button:checked {{ background: {primary}; color: {on_primary}; }}
button.primary, .card button.primary {{ background: {primary}; color: {on_primary}; border-color: transparent; font-weight: 600; }}
button.primary:hover, .card button.primary:hover {{ background: {hover}; color: {on_hover}; }}
button.ghost, .card button.ghost {{ background: transparent; border-color: transparent; }}
button.ghost:hover, .card button.ghost:hover {{ background: {hover}; color: {on_hover}; }}
button.icon {{ padding: 0; min-width: {control}; }}
/* A button that only shows itself when somebody comes close. */
button.small {{ min-height: {row}; min-width: {row}; }}
button.shy {{ opacity: 0; transition: opacity {speed}, background {speed}, color {speed}; }}
.channel:hover button.shy, button.shy:focus-visible {{ opacity: 1; }}

.channel {{ min-width: 0; }}
.rows {{ padding: 0 {card}; }}
.rows > .channel {{ padding: {space_row} 0; }}
.rows > .channel + .channel {{ border-top: 1px solid {outline}; }}
.name {{ font-weight: 600; }}
.percent {{ font-weight: 600; font-feature-settings: "tnum"; transition: color {speed}; }}
.percent.off {{ color: {variant}; }}
.percent.loud {{ color: {hot}; }}
.empty {{ padding: {card}; }}
.logo {{ min-width: {logo}; min-height: {logo}; }}
.logo > * {{ margin: 0 {space_xs}; }}
.logo > .letter {{
  background: {highest}; color: {on_surface}; border-radius: {r_md}; min-width: {row}; min-height: {row};
  font-size: {caption}; font-weight: 700;
}}

/* The player. The light of the cover shines through from behind. */
.plain .panel.player {{ border-left: 1px solid {outline}; }}
.plain .panel.player.left {{ border-left: none; border-right: 1px solid {outline}; }}
.player .glow {{ opacity: 0.5; }}
.player .content {{ background: linear-gradient(to bottom, {surface_thin}, {surface} 85%); }}
.player .bar {{ background: transparent; border-color: transparent; }}
.player .page {{ padding: {space_s} {space_page} {space_page} {space_page}; }}
.player .title {{ font-size: {header}; font-weight: 700; }}
.digits {{ font-feature-settings: "tnum"; }}
.player .page > box > button.icon {{ min-width: {control_l}; min-height: {control_l}; border-radius: {r_mute_main}; }}
.player button.minor {{ color: {variant}; }}
button.play {{
  background: {primary}; color: {on_primary}; border-color: transparent; padding: 0; min-width: {play}; min-height: {play};
  border-radius: {r_play}; transition: background {speed}, color {speed}, transform {speed}, border-radius {playful};
}}
/* The circle becomes a soft square while something plays. */
button.play.on {{ border-radius: {r_play_on}; }}
button.play:hover {{ background: {hover}; color: {on_hover}; }}
button.play:active {{ transform: scale(0.94); }}
.volume {{ min-height: {control}; }}
.waiting {{ padding: {space_xs}; background: {card_thin}; }}
.waiting button.open, .waiting button.open:hover {{ background: transparent; color: {on_surface}; padding: 0 {space_xs}; min-height: {thumb_size}; }}
.waiting:hover {{ border-color: {hover}; }}
.waiting button.icon {{ border-radius: {r_mute}; }}
.thumb {{ min-width: {cover}; min-height: {cover}; border-radius: {r_md}; background: {highest}; }}

.cards undershoot.bottom {{ background: linear-gradient(to top, {surface}, {surface_clear} {space_xl}); }}
.cards undershoot.top {{ background: linear-gradient(to bottom, {surface}, {surface_clear} {space_xl}); }}

/* The mixer. */
.card.strips {{ padding: 0; }}
.strips .rows {{ padding: 0; }}
.strip {{ min-width: {strip}; padding: {card} {space_s}; }}
.strip.main {{ min-width: {strip_main}; }}
.strip .percent {{ font-size: {title}; }}
.strip dropdown > button {{ font-size: {caption}; padding: 0 {space_s}; }}
.strip dropdown arrow {{ min-width: {arrow}; min-height: {arrow}; }}
.rows > .strip, .rows > .strip:first-child, .rows > .strip:last-child {{ padding: {card} {space_s}; }}
.rows > .strip + .strip {{ border-top: none; border-left: 1px solid {outline}; }}

/* Round, and in the color of a warning while there is no sound. */
.mute, .card .mute {{
  min-width: {control}; min-height: {control}; padding: 0; border-radius: {r_mute}; background: {mute}; color: {on_surface};
  border-color: transparent; transition: background {speed}, color {speed}, transform {speed}, border-radius {playful};
}}
.mute.main, .card .mute.main {{ min-width: {control_l}; min-height: {control_l}; border-radius: {r_mute_main}; }}
.strip .mute.main, .card .strip .mute.main, .card.strip .mute.main {{ min-width: {control}; min-height: {control}; border-radius: {r_mute}; }}
.mute:hover, .card .mute:hover {{ background: {hover}; color: {on_hover}; }}
/* The circle becomes a soft square. */
.mute.off, .card .mute.off {{ background: {error_tint}; color: {error}; border-radius: {r_lg}; }}
.mute.main.off, .card .mute.main.off, .card.strip .mute.main.off {{ background: {error}; color: {on_error}; border-radius: {r_xl}; }}
.mute.off:hover, .card .mute.off:hover {{ background: {hover}; color: {on_hover}; }}
.mute:active, .card .mute:active {{ transform: scale(0.92); }}

.segments button {{ border-radius: 0; margin-left: -1px; padding: 0 {space_m}; }}
.segments button:first-child {{ border-radius: {r_md} 0 0 {r_md}; margin-left: 0; }}
.segments button:last-child {{ border-radius: 0 {r_md} {r_md} 0; }}

switch {{
  background: {outline}; border: 1px solid {outline}; border-radius: {track}; outline: none;
  min-width: {switch_width}; min-height: {switch_height}; box-shadow: none; padding: 0;
  transition: background {speed};
}}
switch:hover {{ border-color: {hover}; }}
switch:checked {{ background: {primary}; border-color: {primary}; }}
switch:focus-visible {{ outline: 2px solid {secondary}; outline-offset: 1px; }}
switch > image {{ opacity: 0; min-width: 0; min-height: 0; }}
switch > slider {{
  background: {on_surface}; border: none; box-shadow: none; border-radius: {thumb_radius};
  min-width: {thumb}; min-height: {thumb}; margin: {inset}; transform: scale(0.75); transition: transform {playful};
}}
switch:checked > slider {{ background: {on_primary}; transform: none; }}

dropdown > button {{ padding: 0 {space_m}; }}
dropdown.device > button {{ font-weight: 600; }}
dropdown.quiet > button, .card dropdown.quiet > button {{
  background: transparent; border-color: transparent; color: {variant}; min-height: {row}; padding: 0 {space_xs};
  font-size: {caption}; font-weight: 400;
}}
dropdown.quiet > button:hover, .card dropdown.quiet > button:hover {{ background: {hover}; color: {on_hover}; }}
dropdown.quiet arrow {{ min-width: {arrow}; min-height: {arrow}; }}
dropdown arrow {{ color: inherit; min-width: {space_l}; min-height: {space_l}; }}
popover > contents {{
  background: {container}; color: {on_surface}; border: 1px solid {outline}; border-radius: {r_lg};
  padding: {space_xs}; box-shadow: 0 2px 8px rgba(0, 0, 0, 0.35);
}}
popover > arrow {{ background: transparent; border: none; }}
popover .view, popover listview {{ background: transparent; color: {on_surface}; }}
popover listview > row {{ border-radius: {r_md}; padding: {space_xs} {space_s}; min-height: {row}; }}
popover listview > row:hover {{ background: {hover}; color: {on_hover}; }}
popover listview > row:selected {{ background: {primary}; color: {on_primary}; }}
tooltip {{ background: {highest}; color: {on_surface}; border: 1px solid {outline}; border-radius: {r_md}; box-shadow: none; }}
tooltip label {{ padding: {space_xs}; }}

scrollbar {{ background: transparent; border: none; }}
scrollbar slider {{ background: {outline}; border: none; border-radius: {bar_radius}; min-width: {scroll}; min-height: {scroll}; margin: 2px; }}
scrollbar slider:hover {{ background: {variant}; }}
scrolledwindow undershoot, scrolledwindow overshoot {{ background: none; }}
/* Fades where a list goes on. */
.list undershoot.top {{ background: linear-gradient(to bottom, {container}, {container_clear} {space_xl}); }}
.list undershoot.bottom {{ background: linear-gradient(to top, {container}, {container_clear} {space_xl}); }}
.list undershoot.left {{ background: linear-gradient(to right, {container}, {container_clear} {space_xl}); }}
.list undershoot.right {{ background: linear-gradient(to left, {container}, {container_clear} {space_xl}); }}
"#,
        on_surface = p.on_surface,
        surface = p.surface,
        outline = p.outline,
        low = p.surface_low,
        surface_clear = p.surface.alpha(0.0),
        surface_thin = p.surface.alpha(0.45),
        card_thin = p.surface_container.alpha(0.7),
        container = p.surface_container,
        container_clear = p.surface_container.alpha(0.0),
        highest = p.surface_highest,
        variant = p.on_surface_variant,
        primary = p.primary,
        on_primary = p.on_primary,
        secondary = p.secondary,
        error = p.error,
        on_error = p.on_error,
        hover = p.hover,
        on_hover = p.on_hover,
        error_tint = p.error.alpha(0.18),
        hot = p.primary.mix(p.error, 0.75),
        mute = p.surface_container.mix(p.on_surface, 0.1),
        body = px(BODY),
        caption = px(13.0),
        title = px(16.0),
        header = px(20.0),
        space_xs = px(4.0),
        space_s = px(8.0),
        space_m = px(12.0),
        space_l = px(20.0),
        space_xl = px(24.0),
        card = px(20.0),
        space_page = px(28.0),
        space_row = px(16.0),
        arrow = px(14.0),
        control = px(34.0),
        control_l = px(42.0),
        row = px(26.0),
        logo = px(34.0),
        play = px(58.0),
        cover = px(THUMB),
        thumb_size = px(50.0),
        r_play = pill(29.0),
        r_play_on = pill(16.0),
        strip = px(112.0),
        strip_main = px(136.0),
        r_mute = pill(17.0),
        r_mute_main = pill(21.0),
        r_md = radius(6.0),
        r_lg = radius(9.0),
        r_xl = radius(12.0),
        r_panel = radius(16.0),
        r_panel_inner = radius(15.0),
        track = pill(12.0),
        thumb = px(16.0),
        thumb_radius = pill(8.0),
        inset = px(3.0),
        switch_width = px(40.0),
        switch_height = px(22.0),
        bar_radius = pill(3.0),
        scroll = px(5.0),
    )
}
