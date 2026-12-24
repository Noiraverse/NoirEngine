//! Goals: what has to be true when a replay ends, such as `plate.finished` or
//! `score.Counter.value >= 5`. They're written the way rules in Noira ask.

use noir_core::World;
use noir_core::scene::{Registry, find};

/// One goal, as its line in a replay or after `--goal`.
#[derive(Debug, PartialEq)]
pub struct Goal {
    text: String,
    what: What,
    op: Op,
    value: Value,
}

#[derive(Debug, PartialEq)]
enum What {
    /// How many things have this component.
    Count(String),
    /// A field of the thing with this id, and which component it is in when the goal says so.
    Field(String, Option<String>, String),
    /// Whether the game has ended.
    Over,
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Op {
    Is,
    IsNot,
    AtLeast,
    AtMost,
    Above,
    Below,
}

// Those with two letters first, because `>` begins `>=` too.
const OPS: [(&str, Op); 6] = [
    ("==", Op::Is),
    ("!=", Op::IsNot),
    (">=", Op::AtLeast),
    ("<=", Op::AtMost),
    (">", Op::Above),
    ("<", Op::Below),
];

#[derive(Debug, PartialEq)]
enum Value {
    Number(f64),
    Bool(bool),
    Text(String),
    Color(String),
}

const USAGE: &str = "Write it like `plate.finished`, `score.Counter.value >= 5`, `banner.text == \"WON\"`, `count(all Enemy) == 0` or `over()`.";

fn is_name(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|c| c.is_alphanumeric() || c == '_')
}

impl Goal {
    pub fn parse(text: &str) -> Result<Goal, String> {
        let text = text.trim();
        let wrong = |why: &str| format!("The goal `{text}` {why}. {USAGE}");
        // Only up to a text, which can have any of these in it.
        let plain = &text[..text.find('"').unwrap_or(text.len())];
        let at = plain.find(['=', '!', '<', '>']);
        let (left, op, right) = match at {
            None => (text, Op::Is, "true"),
            Some(i) => {
                let (sign, op) = OPS
                    .into_iter()
                    .find(|(sign, _)| text[i..].starts_with(sign))
                    .ok_or_else(|| wrong("needs `==` to compare"))?;
                (text[..i].trim(), op, text[i + sign.len()..].trim())
            }
        };
        let count = left
            .strip_prefix("count(")
            .and_then(|l| l.strip_suffix(')'))
            .and_then(|l| l.trim().strip_prefix("all "));
        let parts: Vec<_> = left.split('.').map(str::trim).collect();
        let what = match (count, &parts[..]) {
            _ if left == "over()" => What::Over,
            (Some(c), _) if is_name(c.trim()) => What::Count(c.trim().into()),
            (None, [id, field]) if !id.is_empty() && is_name(field) => {
                What::Field((*id).into(), None, (*field).into())
            }
            (None, [id, part, field]) if !id.is_empty() && is_name(part) && is_name(field) => {
                What::Field((*id).into(), Some((*part).into()), (*field).into())
            }
            _ => return Err(wrong("doesn't name a field or a count")),
        };
        let quoted = right.strip_prefix('"').and_then(|r| r.strip_suffix('"'));
        let value = match (quoted, right) {
            (Some(t), _) => Value::Text(t.into()),
            (_, "true") => Value::Bool(true),
            (_, "false") => Value::Bool(false),
            (_, r) if r.starts_with('#') => Value::Color(r.to_ascii_lowercase()),
            (_, r) => match r.parse::<f64>() {
                Ok(n) if n.is_finite() => Value::Number(n),
                _ => {
                    return Err(wrong(
                        "needs a number, true, false, a color or a text in quotes on its right",
                    ));
                }
            },
        };
        if !matches!(value, Value::Number(_)) && !matches!(op, Op::Is | Op::IsNot) {
            return Err(wrong("can only compare numbers that way"));
        }
        if what == What::Over && !matches!(value, Value::Bool(_)) {
            return Err(wrong("has to be `over()` alone or `over() == false`"));
        }
        if matches!(what, What::Count(_)) && !matches!(value, Value::Number(_)) {
            return Err(wrong("has to compare the count with a number"));
        }
        Ok(Goal {
            text: text.into(),
            what,
            op,
            value,
        })
    }

    /// Finds names that no component of the game has, so a typo doesn't look like a goal that wasn't reached.
    pub fn check_names(&self, registry: &Registry) -> Result<(), String> {
        let wrong = |why: String| Err(format!("The goal `{}`: {why}", self.text));
        let schemas = registry.schemas();
        let part = match &self.what {
            What::Over => return Ok(()),
            What::Count(c) => c,
            What::Field(_, Some(c), _) => c,
            What::Field(_, None, field) => {
                let (_, field) = alias(field);
                let known = schemas
                    .iter()
                    .any(|(_, s)| s.iter().any(|(f, _)| *f == field));
                return match known {
                    true => Ok(()),
                    false => wrong(format!("no component has a field `{field}`.")),
                };
            }
        };
        let Some((_, schema)) = schemas.iter().find(|(n, _)| n == part) else {
            return wrong(format!("there is no component `{part}`."));
        };
        if let What::Field(_, Some(_), field) = &self.what
            && !schema.iter().any(|(f, _)| f == field)
        {
            let names: Vec<_> = schema.iter().map(|(f, _)| *f).collect();
            return wrong(format!(
                "`{part}` has no field `{field}`. Its fields are {}.",
                names.join(", ")
            ));
        }
        Ok(())
    }

    /// Whether it's reached in this world. The error says what is there instead.
    pub fn reached(&self, world: &World, registry: &Registry) -> Result<(), String> {
        let not = |why: String| Err(format!("The goal `{}` wasn't reached: {why}", self.text));
        let is = match &self.what {
            What::Over => noir_core::time::over(world).to_string(),
            What::Count(part) => {
                let all = world.entities().into_iter();
                let count = all.filter(|e| registry.fields(world, *e, part).is_some());
                count.count().to_string()
            }
            What::Field(id, part, field) => {
                let Some(e) = find(world, id) else {
                    return not(format!("there is no `{id}` at the end."));
                };
                let (owner, name) = match part {
                    Some(p) => (Some(p.as_str()), field.as_str()),
                    None => alias(field),
                };
                let mut hits: Vec<(&str, String)> = Vec::new();
                for (n, _) in registry.schemas() {
                    if owner.is_some_and(|o| o != n) {
                        continue;
                    }
                    let fields = registry.fields(world, e, n).unwrap_or_default();
                    hits.extend(fields.into_iter().find(|f| f.0 == name).map(|f| (n, f.1)));
                }
                // As in rules, `hero.x` is where it is.
                if part.is_none()
                    && let Some(i) = hits.iter().position(|(n, _)| *n == "Position")
                {
                    hits = vec![hits.swap_remove(i)];
                }
                match hits.len() {
                    0 => return not(format!("`{id}` has no such field at the end.")),
                    1 => hits.remove(0).1,
                    _ => {
                        let all: Vec<_> = hits
                            .iter()
                            .map(|(n, _)| format!("`{id}.{n}.{name}`"))
                            .collect();
                        return not(format!(
                            "it could be {}. Write the one you mean.",
                            all.join(" or ")
                        ));
                    }
                }
            }
        };
        let right = match &self.value {
            Value::Number(want) => {
                let Ok(is) = is.parse::<f64>() else {
                    return not(format!("it is `{is}`, which isn't a number."));
                };
                // Most fields keep fewer digits than the goal can have.
                let same = is == *want || is as f32 == *want as f32;
                match self.op {
                    Op::Is => same,
                    Op::IsNot => !same,
                    Op::AtLeast => same || is > *want,
                    Op::AtMost => same || is < *want,
                    Op::Above => !same && is > *want,
                    Op::Below => !same && is < *want,
                }
            }
            Value::Bool(want) => (is == want.to_string()) == (self.op == Op::Is),
            Value::Text(want) | Value::Color(want) => (is == *want) == (self.op == Op::Is),
        };
        match right {
            true => Ok(()),
            false => not(format!("it is `{is}`.")),
        }
    }
}

/// `vx` and `vy` are short for the fields of `Velocity`, as in rules.
fn alias(field: &str) -> (Option<&str>, &str) {
    match field {
        "vx" => (Some("Velocity"), "x"),
        "vy" => (Some("Velocity"), "y"),
        _ => (None, field),
    }
}

/// Reads the goals of a replay.
pub fn parse(lines: &[String]) -> Result<Vec<Goal>, String> {
    lines.iter().map(|l| Goal::parse(l)).collect()
}

/// Everything that isn't reached, in one text.
pub fn missed(goals: &[Goal], world: &World, registry: &Registry) -> Option<String> {
    let missed = goals
        .iter()
        .filter_map(|g| g.reached(world, registry).err());
    let missed: Vec<_> = missed.collect();
    (!missed.is_empty()).then(|| missed.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let t = "noir-scene 1\n[hero]\nPosition x=12.1 y=-3\nVelocity x=2\nClamp\n[score]\nText text=\"A >= B\" color=#FF0000\n\
                 Counter value=5\n[bar]\nText text=b\nSprite w=1 h=1\n";
        noir_core::scene::load(t, &crate::game::registry(), 0)
            .unwrap()
            .world
    }

    #[test]
    fn goals_are_reached_or_say_why_not() {
        let (w, r) = (world(), crate::game::registry());
        let ask = |t: &str| {
            let g = Goal::parse(t)?;
            g.check_names(&r)?;
            g.reached(&w, &r)
        };
        for yes in [
            "hero.x == 12.1",
            "hero.Position.x>12",
            "hero.y < 0",
            "hero.vx <= 2",
            "score.value != 4",
            "score.text == \"A >= B\"",
            "score.color == #ff0000",
            "count(all Text) == 2",
            "count( all Walker ) == 0",
            "over() == false",
        ] {
            assert_eq!(ask(yes), Ok(()), "{yes}");
        }
        let no = |t: &str, why: &str| {
            let said = ask(t).unwrap_err();
            assert!(said.contains(why), "{said}");
        };
        no("score.value >= 6", "wasn't reached: it is `5`.");
        no("score.value > 5", "it is `5`");
        no("boss.x == 1", "there is no `boss` at the end");
        no("hero.text == \"\"", "`hero` has no such field");
        no(
            "bar.color == #000000",
            "`bar.Sprite.color` or `bar.Text.color`",
        );
        no("hero.speeed == 1", "no component has a field `speeed`");
        no("hero.Position.z == 1", "Its fields are x, y.");
        no("count(all Enmy) == 0", "no component `Enmy`");
        no("hero.x = 1", "needs `==`");
        no("hero.x == left", "needs a number");
        no("score.text > \"a\"", "only compare numbers");
        no("score", "doesn't name a field");
        no("over()", "it is `false`");
        no("over() == 1", "has to be `over()` alone");
        no("count(all Text)", "compare the count with a number");
    }
}
