use super::*;

const STEP: Duration = Duration::from_millis(24);
const CALM: Duration = Duration::from_millis(320);
const GLANCE: Duration = Duration::from_millis(180);
const LIVELY: Duration = Duration::from_millis(80);
const HOLD: Duration = Duration::from_millis(300);
const RARELY: Duration = Duration::from_millis(700);
const OWN: u64 = 3;

fn stirs(drawn: u64, pictures: u64) -> bool {
    drawn > OWN * pictures.max(1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Coat {
    haze: Option<Haze>,
    device: u64,
}

pub(super) struct Wall {
    layer: Layer,
    from: Rc<Bitmap>,
    coat: Coat,
}

fn dry<T>(have: (&Rc<T>, Coat), want: (&Rc<T>, Coat)) -> bool {
    Rc::ptr_eq(have.0, want.0) && have.1 == want.1
}

impl Overlay {
    pub(super) fn paper(&mut self, b: &Rc<Bitmap>, haze: Option<Haze>) -> Result<CompositionBrush> {
        let coat = Coat { haze, device: self.gfx.generation() };
        if let Some(w) = self.wall.as_ref().filter(|w| dry((&w.from, w.coat), (b, coat))) {
            return w.layer.brush().cast();
        }
        let settled = haze.map(|haze| {
            let mut px = b.bgra.clone();
            haze.settle(&mut px);
            Bitmap::new(b.w, b.h, px)
        });
        let layer = self.gfx.layer()?;
        layer.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(settled.as_ref().unwrap_or(b), p.area(), 0.0, 1.0))?;
        layer.stretch()?;
        let brush = layer.brush().cast()?;
        self.wall = Some(Wall { layer, from: b.clone(), coat });
        Ok(brush)
    }
    pub fn stir(&mut self) {
        if self.desktop.is_some() {
            let now = Instant::now();
            self.stirred = now;
            self.behind_at.get_or_insert(now);
        }
    }
    pub(super) fn glass(&self, now: Instant) -> Option<Rect> {
        let seen = |i: Island| self.side.shows(i) || self.carriers.iter().any(|c| c.0 == i && c.1.seen(now));
        let bar = self.bar.iter().filter(|b| seen(b.0)).map(|b| &b.1);
        let rest = [&self.pop, &self.sheet, &self.menu, &self.tip, &self.notice, &self.cargo].into_iter().flatten().chain(self.leaving.iter().map(|l| &l.0));
        let glass = bar.chain(rest).map(|s| &s.glass).filter(|g| g.visible() || g.leaving());
        area(glass.map(|g| (g.shape(now).rect, g.target().rect)), self.scale, self.style.amount.bend, (self.m.w as f32, self.m.h as f32))
    }
    pub(super) fn uncovered(&self, now: Instant) -> bool {
        self.behind_at.is_some() && self.desktop.as_ref().is_some_and(|d| self.glass(now).is_some_and(|g| !d.covers(g)))
    }
    pub(super) fn look_behind(&mut self, now: Instant) {
        let gone = self.side == Side::Gone && self.hide_at.is_none();
        let moving = now < self.moved + HOLD || self.surfaces().any(|s| s.glass.moving(now));
        let need = self.glass(now);
        let growing = moving || !self.leaving.is_empty();
        let Some(desktop) = &mut self.desktop else { return };
        let frame = frames();
        let taken = pictures();
        let stirs = stirs(frame.saturating_sub(self.frame), taken.saturating_sub(self.taken));
        if gone {
            desktop.rest();
            self.behind_at = None;
            return;
        }
        desktop.wait(now);
        if stirs || now < self.stirred + CALM || desktop.blank() {
            let screen = rect(self.m.x as f32, self.m.y as f32, self.m.w as f32, self.m.h as f32);
            if desktop.show(&wins::beneath(self.show, screen)) {
                self.stirred = now;
            }
        }
        let pace = match now < self.stirred + CALM {
            true if moving => Some(GLANCE),
            true => Some(STEP),
            false if moving => Some(RARELY),
            false => stirs.then_some(LIVELY),
        };
        let Some(need) = need.or_else(|| desktop.place()) else {
            self.behind_at = Some(now + GLANCE);
            return;
        };
        let again = desktop.blank() || !desktop.covers(need) || pace.is_some_and(|p| now >= self.pictured + p);
        if again {
            self.pictured = now;
            self.frame = frame;
            self.taken = taken;
        }
        let waits = desktop.look(again, need, growing);
        let soon = (self.pictured + LIVELY).checked_duration_since(now).filter(|d| !d.is_zero());
        let rest = pace.unwrap_or(GLANCE).min(soon.unwrap_or(GLANCE));
        self.behind_at = Some(now + if waits { STEP } else { rest });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_wallpaper_is_painted_again_only_for_a_reason() {
        let (one, two) = (Rc::new(1), Rc::new(1));
        let coat = Coat { haze: Some(Haze::full(true)), device: 1 };
        assert!(dry((&one, coat), (&one.clone(), coat)));
        assert!(!dry((&one, coat), (&two, coat)));
        for other in [Coat { haze: Some(Haze::full(false)), ..coat }, Coat { haze: Some(Haze::new(true, 0.1)), ..coat }, Coat { haze: None, ..coat }, Coat { device: 2, ..coat }] {
            assert!(!dry((&one, coat), (&one, other)));
        }
    }
    #[test]
    fn pictures_of_other_screens_are_no_movement() {
        assert!(!stirs(3, 1) && stirs(4, 1));
        assert!(!stirs(6, 2) && stirs(7, 2));
        assert!(!stirs(3, 0) && stirs(4, 0));
    }
}
