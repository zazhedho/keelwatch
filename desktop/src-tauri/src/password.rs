use unicode_casefold::UnicodeCaseFold;

use crate::http::AppError;

const LENGTH: usize = 24;
const ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!@#$%^&*()-_=+[]{}:,.?";
const SAMPLE_LIMIT: usize = 256 / ALPHABET.len() * ALPHABET.len();

pub(crate) fn generate(name: &str, email: &str) -> Result<String, AppError> {
    let local = email_local_part(email);
    let forbidden: Vec<String> = std::iter::once(name.trim())
        .chain(name.split(|c: char| !c.is_alphabetic() && !c.is_ascii_digit()))
        .chain(std::iter::once(local.as_str()))
        .filter(|part| part.chars().count() >= 3)
        .map(|part| part.case_fold().collect())
        .collect();
    loop {
        let mut random = [0; LENGTH * 2];
        getrandom::fill(&mut random).map_err(|_| AppError::Internal)?;
        let candidate: String = random
            .into_iter()
            .map(usize::from)
            .filter(|&sample| sample < SAMPLE_LIMIT)
            .map(|sample| char::from(ALPHABET[sample % ALPHABET.len()]))
            .take(LENGTH)
            .collect();
        let bytes = candidate.as_bytes();
        if bytes.len() != LENGTH
            || !bytes.iter().any(u8::is_ascii_uppercase)
            || !bytes.iter().any(u8::is_ascii_lowercase)
            || !bytes.iter().any(u8::is_ascii_digit)
            || bytes.iter().all(u8::is_ascii_alphanumeric)
        {
            continue;
        }
        let folded = candidate.to_ascii_lowercase();
        if !forbidden.iter().any(|part| folded.contains(part))
            && !folded.as_bytes().windows(3).any(forbidden_triple)
        {
            return Ok(candidate);
        }
    }
}

fn forbidden_triple(triple: &[u8]) -> bool {
    let [a, b, c] = triple else { return false };
    let digits = triple.iter().all(u8::is_ascii_digit);
    let letters = triple.iter().all(u8::is_ascii_lowercase);
    let step = i16::from(*b) - i16::from(*a);
    (digits && a == b && b == c)
        || ((digits || letters) && step.abs() == 1 && step == i16::from(*c) - i16::from(*b))
}

fn email_local_part(email: &str) -> String {
    let mut email = email.trim_matches(' ').to_lowercase();
    if let Some(separator) = email.find('@') {
        email.truncate(separator);
    }
    email
}

#[cfg(test)]
mod tests {
    #[test]
    fn email_local_part_matches_authkit_normalization() {
        assert_eq!(super::email_local_part("  Wes@Example.test  "), "wes");
    }
}
