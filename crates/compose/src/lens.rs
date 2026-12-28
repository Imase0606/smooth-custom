use crate::desktop::{Scene, Sheet, BLURRED, SHARP, SHRINK};
use crate::effect::{source, Effect};
use crate::glass::Amount;
use std::rc::Rc;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

const BAND: f32 = 44.0;
const BEND: f32 = 52.0;
const WHOLE: Vector2 = Vector2 { X: 1.0, Y: 1.0 };
const COARSE: usize = 2;
const FINE: f32 = 0.8;
const CRISP: f32 = 12.0;
const SPREAD: f32 = 0.13;
const SOFTEN: f32 = 4.5;
const SHARPEST: f32 = 0.25;
const SPARE: f32 = 9.0;
const SLOPE: f32 = 1.7;
const LEAST: f32 = 0.05;
const SHARE: f32 = 0.38;
const MOST: f32 = 0.49;
pub(crate) const SWELL: f32 = 2.0;

struct Hue {
    name: &'static HSTRING,
    share: [f32; 3],
    side: f32,
}

const PURE: f32 = 0.8;
const REST: f32 = 1.0 - PURE;
const PLAIN: [Hue; 1] = [Hue { name: h!("all"), share: [1.0, 1.0, 1.0], side: 0.0 }];
const RAINBOW: [Hue; 3] = [
    Hue { name: h!("warm"), share: [PURE, REST, 0.0], side: -1.0 },
    Hue { name: h!("middle"), share: [REST, 1.0 - 2.0 * REST, REST], side: 0.0 },
    Hue { name: h!("cold"), share: [0.0, REST, PURE], side: 1.0 },
];

impl Hue {
    fn bends(&self, amount: Amount) -> f32 {
        amount.bend * (1.0 + self.side * SPREAD * amount.fringe)
    }
}

fn hues(amount: Amount) -> &'static [Hue] {
    if amount.fringe * amount.bend > 0.0 {
        &RAINBOW
    } else {
        &PLAIN
    }
}

struct Cut {
    rings: usize,
}

const LEAST_WIDE: f32 = 8.0;
const FEW: f32 = 14.0;
const MANY: f32 = 24.0;

impl Cut {
    /// The more it bends, the thinner the rings, so that no line shows a step.
    fn thin(bend: f32) -> Cut {
        Cut { rings: (MANY * bend).clamp(FEW, MANY) as usize }
    }
    /// Blur hides the steps of wider ones.
    fn wide(bend: f32, blur: f32) -> Cut {
        Cut { rings: (MANY * 0.7 * bend / blur.max(SHARPEST)).clamp(LEAST_WIDE, MANY) as usize }
    }
    fn edge(&self, ring: usize) -> f32 {
        BAND * ring as f32 / self.rings as f32
    }
    fn middle(&self, ring: usize) -> f32 {
        ((self.edge(ring) + self.edge(ring + 1)) / 2.0).min(BAND)
    }
}

/// How much is blurred so far from the rim.
fn blurred(depth: f32, blur: f32) -> f32 {
    if blur <= SHARPEST {
        return 0.0;
    }
    let far = (depth - CRISP / blur.min(1.0)) / (SOFTEN * blur);
    let share = 1.0 / (1.0 + (-SLOPE * far).exp());
    if share < LEAST {
        0.0
    } else if share > 1.0 - LEAST {
        1.0
    } else {
        share
    }
}
fn bend(depth: f32) -> f32 {
    let u = (1.0 - depth / BAND).max(0.0);
    BEND * u * u
}

pub(crate) fn reach(unit: f32, amount: f32) -> f32 {
    BEND * SWELL * unit * amount
}

pub(crate) struct Refraction {
    pub visual: ContainerVisual,
    _thick: CompositionPropertySet,
    _seen: (Rc<Sheet>, Rc<Vec<CompositionSurfaceBrush>>),
}

struct Ring<'a> {
    c: &'a Compositor,
    shape: &'a CompositionPropertySet,
    thick: CompositionPropertySet,
}

impl Ring<'_> {
    fn expr(&self, e: impl Into<String>) -> Result<ExpressionAnimation> {
        let x = self.c.CreateExpressionAnimationWithExpression(&HSTRING::from(e.into()))?;
        x.SetReferenceParameter(h!("g"), self.shape)?;
        x.SetReferenceParameter(h!("b"), &self.thick)?;
        Ok(x)
    }
    fn clip(&self, from: f32) -> Result<CompositionGeometricClip> {
        let round = self.c.CreateRoundedRectangleGeometry()?;
        round.StartAnimation(h!("Offset"), &self.expr(format!("b.deep * {from}"))?)?;
        round.StartAnimation(h!("Size"), &self.expr(format!("(b.half - b.deep * {from}) * 2"))?)?;
        round.StartAnimation(h!("CornerRadius"), &self.expr(format!("Max(Vector2(b.r, b.r) - b.deep * {from}, Vector2(0, 0))"))?)?;
        self.c.CreateGeometricClipWithGeometry(&round)
    }
    fn bent(&self, sheet: &Sheet, which: &HSTRING, middle: f32, bends: f32) -> Result<CompositionSurfaceBrush> {
        let seen = self.c.CreateSurfaceBrushWithSurface(&sheet.surface())?;
        crate::gfx::lay(&seen)?;
        let f = format!("(b.half - {middle} * b.deep) / (b.half - {} * b.deep)", middle - bends * bend(middle));
        seen.StartAnimation(h!("Scale"), &self.expr(format!("Vector2({SHRINK}, {SHRINK}) * {f}"))?)?;
        let place = self.expr(format!("b.half + (b.from + s.{which}) * {f}"))?;
        place.SetReferenceParameter(h!("s"), &sheet.place)?;
        seen.StartAnimation(h!("Offset"), &place)?;
        Ok(seen)
    }
    fn lay(&self, onto: &ContainerVisual, cut: &Cut, ring: usize, brush: &CompositionBrush, share: f32) -> Result<()> {
        let seen = self.c.CreateSpriteVisual()?;
        seen.SetRelativeSizeAdjustment(WHOLE)?;
        seen.SetBrush(brush)?;
        if ring > 0 {
            seen.SetClip(&self.clip(cut.edge(ring))?)?;
        }
        if !ring.is_multiple_of(COARSE) && ring < cut.rings {
            seen.StartAnimation(h!("Opacity"), &self.expr(format!("b.t < {FINE} ? 0 : {share}"))?)?;
        } else {
            seen.SetOpacity(share)?;
        }
        onto.Children()?.InsertAtTop(&seen)
    }
}

impl Refraction {
    pub fn new(c: &Compositor, shape: &CompositionPropertySet, scene: &Scene, unit: f32, amount: Amount) -> Result<Refraction> {
        let r = Ring { c, shape, thick: c.CreatePropertySet()? };
        r.thick.InsertScalar(h!("t"), 1.0)?;
        r.thick.InsertScalar(h!("r"), 0.0)?;
        for name in [h!("half"), h!("deep"), h!("from")] {
            r.thick.InsertVector2(name, Vector2::default())?;
        }
        let more = reach(unit, amount.bend) + SPARE * unit * amount.blur.max(SHARPEST);
        let sheet = scene.sheet(c, more, [SHARPEST, amount.blur.max(SHARPEST)].map(|b| SOFTEN * unit * b / SHRINK))?;
        let thick = format!("Min(Min({unit}, Min(g.w, g.h) * {}) * g.k, Min(g.w, g.h) * {})", SHARE / BAND, MOST / BAND);
        let from = "Vector2(g.w * (g.ax - 0.5) - g.px, g.h * (g.ay - 0.5) - g.py)";
        for (name, e) in [(h!("t"), thick.as_str()), (h!("r"), "Min(g.r, g.h / 2)"), (h!("half"), "Vector2(g.w / 2, g.h / 2)"), (h!("deep"), "Vector2(b.t, b.t)"), (h!("from"), from)] {
            r.thick.StartAnimation(name, &r.expr(e)?)?;
        }

        let visual = c.CreateContainerVisual()?;
        visual.StartAnimation(h!("Offset"), &r.expr("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)")?)?;
        visual.StartAnimation(h!("Size"), &r.expr("Vector2(g.w, g.h)")?)?;
        let hues = hues(amount);
        let parted = Effect::sum(hues.iter().map(|h| Effect::only(source(h.name)?, h.share, hues.len()).cast()).collect::<Result<_>>()?);
        let look = c.CreateEffectFactory(&parted)?;
        let (mut sharp, mut soft) = (vec![], vec![]);
        let (thin, wide) = (Cut::thin(amount.bend), Cut::wide(amount.bend, amount.blur));
        let mut blur = |cut: &Cut, i: usize, share: f32| {
            let bent = r.bent(&sheet, BLURRED, cut.middle(i), amount.bend)?;
            r.lay(&visual, cut, i, &bent.cast()?, share)?;
            soft.push(bent);
            Ok::<_, Error>(())
        };
        let mut inner = BAND;
        for i in 0..=thin.rings {
            let share = blurred(thin.middle(i), amount.blur);
            if share < 1.0 {
                let brush = look.CreateBrush()?;
                for hue in hues {
                    let bent = r.bent(&sheet, SHARP, thin.middle(i), hue.bends(amount))?;
                    brush.SetSourceParameter(hue.name, &bent)?;
                    sharp.push(bent);
                }
                r.lay(&visual, &thin, i, &brush.cast()?, 1.0)?;
            }
            if share > 0.0 {
                blur(&thin, i, share)?;
            }
            if share == 1.0 && i.is_multiple_of(COARSE) {
                inner = thin.edge(i);
                break;
            }
        }
        for i in (0..=wide.rings).filter(|i| wide.edge(*i) > inner) {
            blur(&wide, i, 1.0)?;
        }
        sharp.append(&mut soft);
        let served = sheet.serve(sharp);
        Ok(Refraction { visual, _thick: r.thick, _seen: (sheet, served) })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::{tests::*, Desktop};
    use crate::gfx::Gfx;
    use smooth_shapes::color::{rgb, Haze};
    use windows_numerics::Vector3;

    const STRONGEST: f32 = 2.0;
    const LOOK: Amount = Amount { blur: 0.0, bend: 1.7, fringe: 1.6, flex: 0.0 };

    #[test]
    fn the_bend_ends_where_the_middle_begins() {
        assert_eq!((bend(0.0), bend(BAND)), (BEND, 0.0));
        assert!((0..440).all(|i| bend(i as f32 / 10.0) > bend(i as f32 / 10.0 + 0.1)));
        assert!(reach(1.0, 1.0) >= BEND * SWELL);
    }
    #[test]
    fn rings_fill_the_band() {
        for cut in [Cut::thin(0.0), Cut::thin(0.7), Cut::thin(STRONGEST), Cut::wide(0.5, 1.4), Cut::wide(STRONGEST, 0.0)] {
            assert_eq!((cut.edge(0), cut.edge(cut.rings), cut.middle(cut.rings)), (0.0, BAND, BAND));
        }
    }
    #[test]
    fn the_rim_stays_sharp_and_the_middle_is_blurred() {
        let depths = || (0..=440).map(|i| i as f32 / 10.0);
        assert!([0.0, SHARPEST].into_iter().all(|b| depths().all(|d| blurred(d, b) == 0.0)));
        for blur in [0.5, 1.0, 1.4, 2.0] {
            assert!(blurred(0.0, blur) < 0.2 && blurred(BAND, blur) == 1.0, "{blur}");
            assert!(depths().zip(depths().skip(1)).all(|(a, b)| blurred(a, blur) <= blurred(b, blur)));
        }
    }
    #[test]
    fn the_colours_add_up_to_white() {
        for hues in [&PLAIN[..], &RAINBOW[..]] {
            for i in 0..3 {
                assert!((hues.iter().map(|h| h.share[i]).sum::<f32>() - 1.0).abs() < 1e-6);
            }
            assert_eq!(hues.iter().map(|h| h.side).sum::<f32>(), 0.0);
        }
        assert_eq!(hues(Amount { fringe: 0.0, ..LOOK }).len(), 1);
        assert_eq!(hues(Amount { bend: 0.0, ..LOOK }).len(), 1);
        assert_eq!(hues(LOOK).len(), RAINBOW.len());
    }
    #[test]
    fn the_strongest_edge_stays_within_reach() {
        const STEPS: usize = 440;
        for amount in [0.0, 0.5, 1.0, 1.5, STRONGEST] {
            for bends in RAINBOW.each_ref().map(|h| h.bends(Amount { bend: amount, fringe: STRONGEST, ..LOOK })) {
                let from = |i: usize| {
                    let depth = BAND * i as f32 / STEPS as f32;
                    (depth, depth - bends * bend(depth))
                };
                assert_eq!(from(STEPS), (BAND, BAND));
                for (depth, seen) in (0..=STEPS).map(from) {
                    assert!(seen <= depth && seen >= -reach(1.0, amount));
                    let half = BAND / MOST / 2.0;
                    let shrunk = (half - depth) / (half - seen);
                    assert!(shrunk > 0.0 && shrunk <= 1.0);
                }
                assert!((0..STEPS).map(|i| from(i + 1).1 - from(i).1).all(|d| d > 0.0));
            }
        }
    }

    fn line(gfx: &Rc<Gfx>, amount: Amount) -> Vec<[f32; 3]> {
        const SLOPE: f32 = 30.0;
        let c = &gfx.compositor;
        let mut d = Desktop::new(gfx, 0, SIZE, None, rgb(0), Haze::full(true)).unwrap();
        behind(&d, &sheet(gfx, 0x303030));
        let bar = sheet(gfx, 0xd0d0d0);
        bar.SetSize(Vector2 { X: 14.0, Y: 900.0 }).unwrap();
        bar.SetOffset(Vector3 { X: 493.0, Y: -200.0, Z: 0.0 }).unwrap();
        bar.SetCenterPoint(Vector3 { X: 7.0, Y: 450.0, Z: 0.0 }).unwrap();
        bar.SetRotationAngleInDegrees(SLOPE).unwrap();
        behind(&d, &bar);
        picture(&mut d);
        let shape = c.CreatePropertySet().unwrap();
        for (name, v) in [(h!("px"), 300.0), (h!("py"), 200.0), (h!("w"), 400.0), (h!("h"), 300.0), (h!("ax"), 0.0), (h!("ay"), 0.0), (h!("r"), 28.0), (h!("k"), 1.0)] {
            shape.InsertScalar(name, v).unwrap();
        }

        let bent = Refraction::new(c, &shape, &d.scene(), 1.0, amount).unwrap();
        let held = c.CreateContainerVisual().unwrap();
        held.SetOffset(Vector3 { X: -300.0, Y: -200.0, Z: 0.0 }).unwrap();
        held.Children().unwrap().InsertAtTop(&bent.visual).unwrap();
        let px = photo(gfx, &held.cast().unwrap());
        let middle = |y: usize, colour: usize| {
            let row = |x: usize| px[(y * 400 + x) * 4 + colour] as f32;
            let dark = row(60).min(row(340));
            let (sum, at) = (60..340).map(|x| (x, (row(x) - dark - 12.0).max(0.0))).fold((0.0, 0.0), |(s, a), (x, v)| (s + v, a + v * x as f32));
            at / sum
        };
        (0..70).map(|y| [0, 1, 2].map(|colour| middle(y, colour))).collect()
    }
    #[test]
    fn a_line_bends_in_one_smooth_curve() {
        let (_queue, gfx) = stage();
        let usual = Amount::default();
        for amount in [usual, Amount { bend: 0.5, blur: 1.4, ..usual }, LOOK, Amount { blur: 0.5, ..LOOK }, Amount { blur: 1.0, ..LOOK }] {
            let at = line(&gfx, amount);
            let jumps = at.windows(3).flat_map(|w| [0, 1, 2].map(|i| (w[0][i] - 2.0 * w[1][i] + w[2][i]).abs()));
            let most = jumps.fold(0.0, f32::max);
            assert!(most < 1.2, "{amount:?} {most} {at:?}");
        }
    }
    #[test]
    fn colours_part_at_the_edge_and_meet_inside() {
        let apart = |a: &[f32; 3]| (a[0] - a[2]).abs();
        let (_queue, gfx) = stage();
        let at = line(&gfx, LOOK);
        assert!(apart(&at[3]) > 1.0 && apart(&at[3]) > apart(&at[20]) && apart(&at[60]) < 0.1, "{at:?}");
        assert!((at[3][1] - at[3][0]) * (at[3][2] - at[3][1]) > 0.0);
        assert!(line(&gfx, Amount { fringe: 0.0, ..LOOK }).iter().all(|a| apart(a) < 0.1));
    }
}
