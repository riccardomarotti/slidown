use scraper::{Html, Selector};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub horizontal: usize,
    pub vertical: usize,
}

impl Position {
    pub fn fragment(self) -> String {
        format!("/{}/{}", self.horizontal, self.vertical)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slide {
    pub position: Position,
    markup: String,
    stack_attributes: Vec<(String, String)>,
}

/// Reveal's horizontal indexes count all direct sections, not only stacks.
pub fn extract(html: &str) -> Vec<Slide> {
    let document = Html::parse_document(html);
    let selector = Selector::parse("div.reveal > div.slides").expect("static selector");
    let Some(container) = document.select(&selector).next() else {
        return Vec::new();
    };
    let mut result = Vec::new();

    for (horizontal, section) in container
        .child_elements()
        .filter(|node| node.value().name() == "section")
        .enumerate()
    {
        let children: Vec<_> = section
            .child_elements()
            .filter(|node| node.value().name() == "section")
            .collect();
        if children.is_empty() {
            result.push(Slide {
                position: Position { horizontal, vertical: 0 },
                markup: section.html(),
                stack_attributes: Vec::new(),
            });
        } else {
            let mut attrs: Vec<_> = section
                .value()
                .attrs()
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect();
            attrs.sort_unstable();
            for (vertical, child) in children.into_iter().enumerate() {
                result.push(Slide {
                    position: Position { horizontal, vertical },
                    markup: child.html(),
                    stack_attributes: attrs.clone(),
                });
            }
        }
    }
    result
}

/// Return the first modified slide; on a trailing deletion use the last
/// surviving slide. Equal decks (e.g. a theme-only change) keep the current
/// browser position.
pub fn first_change(old: &[Slide], new: &[Slide]) -> Option<Position> {
    if old == new {
        return None;
    }
    if let Some((_, changed)) = old.iter().zip(new).find(|(a, b)| a != b) {
        return Some(changed.position);
    }
    if new.len() > old.len() {
        return Some(new[old.len()].position);
    }
    new.last().map(|slide| slide.position).or(Some(Position {
        horizontal: 0,
        vertical: 0,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(sections: &str) -> Vec<Slide> {
        extract(&format!("<div class='reveal'><div class='slides'>{sections}</div></div>"))
    }

    #[test]
    fn mixed_horizontal_and_vertical_indexes() {
        let old = deck("<section>A</section><section><section>B</section><section>C</section></section><section>D</section><section><section>E</section><section>F</section></section>");
        let new = deck("<section>A</section><section><section>B</section><section>C</section></section><section>D</section><section><section>E</section><section>changed</section></section>");
        assert_eq!(first_change(&old, &new), Some(Position { horizontal: 3, vertical: 1 }));
    }

    #[test]
    fn image_and_markup_changes_are_detected() {
        let old = deck("<section>A</section><section><img src='a.svg'></section>");
        let new = deck("<section>A</section><section><img src='b.svg'></section>");
        assert_eq!(first_change(&old, &new), Some(Position { horizontal: 1, vertical: 0 }));
    }

    #[test]
    fn insertion_and_trailing_deletion() {
        let old = deck("<section>A</section><section>B</section>");
        let new = deck("<section>A</section><section>B</section><section>C</section>");
        assert_eq!(first_change(&old, &new), Some(Position { horizontal: 2, vertical: 0 }));
        assert_eq!(first_change(&new, &old), Some(Position { horizontal: 1, vertical: 0 }));
    }

    #[test]
    fn deleting_vertical_slide_keeps_valid_position() {
        let old = deck("<section>A</section><section><section>B</section><section>C</section></section>");
        let new = deck("<section>A</section><section><section>B</section></section>");
        assert_eq!(first_change(&old, &new), Some(Position { horizontal: 1, vertical: 0 }));
    }

    #[test]
    fn identical_slides_preserve_position() {
        let slides = deck("<section>same</section>");
        assert_eq!(first_change(&slides, &slides), None);
    }

    #[test]
    fn stack_attributes_are_detected() {
        let old = deck("<section data-background='red'><section>A</section></section>");
        let new = deck("<section data-background='blue'><section>A</section></section>");
        assert_eq!(first_change(&old, &new), Some(Position { horizontal: 0, vertical: 0 }));
    }
}
