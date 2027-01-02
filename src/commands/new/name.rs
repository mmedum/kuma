//! The file name of a new item, made from its title.

use unicode_normalization::UnicodeNormalization as _;
use unicode_normalization::char::is_combining_mark;

use crate::commands::new::{NewError, NewItem};
use crate::page::files;
use crate::page::kind::is_date;
use crate::page::kinds::{FileName, Kind};

/// The file name without `.md`: the short name, with the date first for a dated kind. A short
/// name that already starts with that date keeps one.
pub(crate) fn file_stem(
    kind: &Kind,
    request: &NewItem<'_>,
    values: &[(String, String)],
) -> Result<String, NewError> {
    let short = match request.name {
        Some(name) => {
            let slug = slug(name);
            if slug != name {
                let instead = if slug.is_empty() || leaves_out_a_letter(name) {
                    String::new()
                } else {
                    format!("; use `{slug}`")
                };
                return Err(NewError::Name(format!(
                    "the name `{name}` is not lowercase Latin letters, digits and hyphens{instead}"
                )));
            }
            slug
        }
        None => name_of(request.title)?,
    };
    // The date in front of a dated name keeps it apart from the reserved ones.
    if files::RESERVED_NAMES.contains(&short.as_str()) && kind.file_name == FileName::ShortName {
        return Err(NewError::Name(format!(
            "the store keeps the name `{short}.md` for a file that is no item; give another with `--name`"
        )));
    }
    if short.is_empty() {
        return Err(NewError::Name(
            "the title gives no file name; give one with `--name`".to_owned(),
        ));
    }
    match kind.file_name {
        FileName::ShortName | FileName::Numbered => Ok(short),
        FileName::Dated => {
            let field = kind.date_field.as_deref().unwrap_or("created");
            let date = values
                .iter()
                .find(|(key, _)| key == field)
                .map(|(_, value)| value.as_str())
                .filter(|value| is_date(value))
                .ok_or_else(|| {
                    NewError::Field(format!(
                        "a {} is named after `{field}`; give it with `--field {field}=YYYY-MM-DD`",
                        kind.name
                    ))
                })?;
            let rest = match short.strip_prefix(date) {
                Some("") => "",
                Some(rest) => rest.strip_prefix('-').unwrap_or(&short),
                None => &short,
            };
            if rest.is_empty() {
                return Err(NewError::Name(format!(
                    "only the date is left for the file name, and `{field}` gives that already; give one with `--name`"
                )));
            }
            if request.name.is_some() && rest == short && starts_with_date(rest) {
                return Err(NewError::Name(format!(
                    "the file name starts with the date in `{field}`, {date}; leave the date out of the name `{short}`"
                )));
            }
            Ok(format!("{date}-{rest}"))
        }
    }
}

/// The short name that a title gives, or an empty one when it gives none.
fn name_of(title: &str) -> Result<String, NewError> {
    let slug = slug(title);
    if !slug.is_empty() && leaves_out_a_letter(title) {
        return Err(NewError::Name(
            "a file name holds only lowercase Latin letters, digits and hyphens, so it would leave out part of the title; give one with `--name`".to_owned(),
        ));
    }
    Ok(slug)
}

fn starts_with_date(short: &str) -> bool {
    short
        .split_at_checked(10)
        .is_some_and(|(date, rest)| is_date(date) && (rest.is_empty() || rest.starts_with('-')))
}

/// The plain letters for a lowercase letter that is more than a plain one with accents, or that
/// people write in another way than without its accent.
fn plain_letters(c: char) -> Option<&'static str> {
    Some(match c {
        'æ' | 'ä' => "ae",
        'ø' | 'ö' | 'œ' => "oe",
        'å' => "aa",
        'ü' => "ue",
        'ß' => "ss",
        'þ' => "th",
        'đ' | 'ð' => "d",
        'ħ' => "h",
        'ı' => "i",
        'ł' => "l",
        'ŧ' => "t",
        _ => return None,
    })
}

/// Whether `text` holds a letter or a digit of which [`slug`] keeps nothing, such as one of another
/// script.
fn leaves_out_a_letter(text: &str) -> bool {
    text.to_lowercase().nfd().any(|c| {
        (c.is_alphabetic() || c.is_numeric())
            && !c.is_ascii()
            && !is_combining_mark(c)
            && plain_letters(c).is_none()
            && !is_sign(c)
    })
}

/// Whether Unicode counts this lowercase character as a letter although people use it as a sign: an
/// ordinal sign, an apostrophe as in "Hawaiʻi", or an emoji such as ℹ, Ⓜ and 🅿.
fn is_sign(c: char) -> bool {
    matches!(c, 'ª' | 'º' | 'ʹ'..='ˁ' | 'ℹ' | 'ⓐ'..='ⓩ' | '🄰'..='🆉')
}

/// Lowercase letters, digits and single hyphens, made from free text. Latin letters
/// become their plain spelling.
fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().nfc() {
        match plain_letters(c) {
            Some(letters) => out.push_str(letters),
            // A letter with accents is its plain letter, and the accents as characters after it.
            None => {
                for part in std::iter::once(c)
                    .nfd()
                    .filter(|&part| !is_combining_mark(part))
                {
                    match plain_letters(part) {
                        Some(letters) => out.push_str(letters),
                        None if part.is_ascii_alphanumeric() => out.push(part),
                        None => out.push('-'),
                    }
                }
            }
        }
    }
    let parts: Vec<&str> = out.split('-').filter(|part| !part.is_empty()).collect();
    let mut slug = String::new();
    for part in parts {
        // A long title gives a long name; 60 characters keep a path readable.
        if !slug.is_empty() && slug.len() + 1 + part.len() > 60 {
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(part);
    }
    slug
}
