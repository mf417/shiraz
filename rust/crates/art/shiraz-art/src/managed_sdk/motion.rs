// SPDX-License-Identifier: GPL-3.0-only
//! Motion in the managed renderer. Only the trusted window and animation
//! classes are extended, independently of the app and its target SDK.

mod curves;
mod layers;
mod pages;
mod panels;
mod raster;
mod surfaces;
mod vectors;

use super::{dex::*, dex_error};
use crate::Result;
use smali::smali_ops::{DexOp::*, p, v};
use smali::types::{
    Modifier, SmaliClass,
    SmaliOp::{self, Label, Op},
};

const PATH: &str = "Landroid/graphics/Path;";
const INTERPOLATOR: &str = "Landroid/view/animation/PathInterpolator;";
const TRANSITION: &str = "Lshiraz/runtime/ActivityTransition;";
const RENDERER: &str = "Lshiraz/runtime/ActivityRunner$6;";
const TRANSLATE: &str = "Landroid/view/animation/TranslateAnimation;";
const ANIMATION: &str = "Landroid/view/animation/Animation;";
const TRANSFORM: &str = "Landroid/view/animation/Transformation;";
const BITMAP: &str = "Landroid/graphics/Bitmap;";
const VIEW: &str = "Landroid/view/View;";
const OVERLAY: &str = "Lshiraz/runtime/DialogOverlay;";
const ENTRY: &str = "Lshiraz/runtime/DialogOverlay$Entry;";
const ENTRANCE: &str = "Lshiraz/runtime/DialogOverlay$1;";
const CANVAS: &str = "Landroid/graphics/Canvas;";
const NATIVE: &str = "Lshiraz/runtime/NativeBitmap;";
const THEME: &str = "Landroid/content/res/Resources$Theme;";
pub(super) const CLASSES: [&str; 12] = [
    THEME,
    BITMAP,
    PATH,
    INTERPOLATOR,
    TRANSLATE,
    TRANSITION,
    RENDERER,
    OVERLAY,
    ENTRY,
    ENTRANCE,
    CANVAS,
    NATIVE,
];

pub(super) fn extend(classes: &mut [SmaliClass]) -> Result<()> {
    // The test framework and some small deployments omit entire subsystems.
    let present = |name| classes.iter().any(|c| c.name.as_jni_type() == name);
    let curves = present(PATH) && present(INTERPOLATOR);
    let pages = present(TRANSITION) && present(TRANSLATE);
    let panels = present(OVERLAY) && present(ENTRY) && present(ENTRANCE);
    let raster = present(CANVAS) && present(NATIVE);
    let layers = raster && pages && present(BITMAP);
    let vectors = present(THEME) && present(super::xml::DRAWABLE);
    for class in classes {
        match class.name.as_jni_type().as_str() {
            PATH if curves => curves::key(class),
            INTERPOLATOR if curves => curves::extend(class)?,
            TRANSLATE if pages => pages::translate(class),
            TRANSITION if pages => {
                pages::extend(class)?;
                surfaces::extend(class)?;
                if layers {
                    layers::hook(class)?;
                }
            }
            BITMAP if layers => layers::bitmap(class),
            RENDERER if pages => surfaces::renderer(class)?,
            OVERLAY if panels => panels::start(class)?,
            ENTRY if panels => panels::entry(class),
            ENTRANCE if panels => panels::update(class)?,
            NATIVE if raster => raster::install(class)?,
            CANVAS if raster => raster::canvas(class)?,
            THEME if vectors => vectors::theme(class),
            super::resources::RESOURCES if vectors => vectors::resources(class)?,
            super::xml::DRAWABLE if vectors => vectors::drawable(class)?,
            _ => {}
        }
    }
    Ok(())
}
