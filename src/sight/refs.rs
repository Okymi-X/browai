//! Numbers the model uses to name elements. A number is never reused, so an old one
//! can fail but can never hit a different element.

use crate::page::frames::Token;
use std::cell::RefCell;
use std::collections::HashMap;

/// An element: the document it is in and its number inside that document.
pub type Place = (Token, u32);

#[derive(Default)]
pub struct Refs {
    places: RefCell<Vec<Place>>,
    numbers: RefCell<HashMap<Place, u32>>,
}

impl Refs {
    pub fn number(&self, token: &Token, local: u32) -> u32 {
        let place = (token.clone(), local);
        *self
            .numbers
            .borrow_mut()
            .entry(place.clone())
            .or_insert_with(|| {
                let mut places = self.places.borrow_mut();
                places.push(place);
                places.len() as u32
            })
    }

    pub fn place(&self, number: u32) -> Option<Place> {
        let index = (number as usize).checked_sub(1)?;
        self.places.borrow().get(index).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_stable_and_unique() {
        let refs = Refs::default();
        let (first, second): (Token, Token) = ("a".into(), "b".into());
        assert_eq!(refs.number(&first, 7), 1);
        assert_eq!(refs.number(&second, 7), 2);
        assert_eq!(refs.number(&first, 7), 1);
        assert_eq!(refs.place(2), Some((second, 7)));
        assert_eq!(refs.place(0), None);
        assert_eq!(refs.place(3), None);
    }
}
