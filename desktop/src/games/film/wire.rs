//! Film / ambilight wire lines (`Mrrrgggbbb`).

pub fn wire_film_color(r: u8, g: u8, b: u8) -> String {
    format!("M{r:03}{g:03}{b:03}")
}

pub fn wire_film_off() -> &'static str {
    "M0"
}
