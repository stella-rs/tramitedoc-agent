//! Puerto de `textwrap.wrap(text, width)` de Python (valores por defecto:
//! `break_long_words=True`, `break_on_hyphens=True`, `drop_whitespace=True`).
//! El corte de líneas define el tamaño de la caja del sello.

const WS: [char; 6] = ['\t', '\n', '\x0b', '\x0c', '\r', ' '];

fn is_letter(c: char) -> bool {
    // `[^\d\W]`: caracteres de palabra que no son dígitos.
    (c.is_alphanumeric() || c == '_') && !c.is_numeric()
}

/// `\w` de Python.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `[\w!"'&.,?]`
fn is_word_punct(c: char) -> bool {
    is_word(c) || "!\"'&.,?".contains(c)
}

/// ¿En `i` empieza una raya `-{2,}` seguida de `\w`? Devuelve su largo.
fn em_dash_at(chars: &[char], i: usize) -> Option<usize> {
    let n = chars[i..].iter().take_while(|c| **c == '-').count();
    (n >= 2 && chars.get(i + n).copied().is_some_and(is_word)).then_some(n)
}

fn len(s: &str) -> usize {
    s.chars().count()
}

pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let text: String = text
        .chars()
        .map(|c| if WS.contains(&c) { ' ' } else { c })
        .collect();
    let mut chunks = split_exact(&text);
    chunks.reverse();
    let mut lines: Vec<String> = Vec::new();
    while !chunks.is_empty() {
        let mut cur: Vec<String> = Vec::new();
        let mut cur_len = 0;
        if chunks.last().is_some_and(|c| c.trim().is_empty()) && !lines.is_empty() {
            chunks.pop();
        }
        while let Some(c) = chunks.last() {
            let l = len(c);
            if cur_len + l <= width {
                cur_len += l;
                cur.push(chunks.pop().unwrap());
            } else {
                break;
            }
        }
        if chunks.last().is_some_and(|c| len(c) > width) {
            let space_left = if width < 1 { 1 } else { width - cur_len };
            let chunk: Vec<char> = chunks.last().unwrap().chars().collect();
            let mut end = space_left;
            if chunk.len() > space_left {
                let head: String = chunk[..space_left].iter().collect();
                if let Some(h) = head.rfind('-').map(|b| head[..b].chars().count())
                    && h > 0
                    && chunk[..h].iter().any(|c| *c != '-')
                {
                    end = h + 1;
                }
            }
            cur.push(chunk[..end].iter().collect());
            *chunks.last_mut().unwrap() = chunk[end..].iter().collect();
            if chunks.last().is_some_and(|c| c.is_empty()) {
                chunks.pop();
            }
        }
        if cur.last().is_some_and(|c| c.trim().is_empty()) {
            cur.pop();
        }
        if !cur.is_empty() {
            lines.push(cur.concat());
        }
    }
    lines
}

/// Trozos como `TextWrapper._split` (`wordsep_re`, sin la regla de rayas `--`):
/// espacios y palabras, cortando después de un guion "de palabra"
/// `-(?:(?<=L{2}-)|(?<=L-L-))(?=L-?L)`.
fn split_exact(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        if chars[i] == ' ' {
            while i < chars.len() && chars[i] == ' ' {
                i += 1;
            }
        } else if let Some(n) = (i > 0 && is_word_punct(chars[i - 1]))
            .then(|| em_dash_at(&chars, i))
            .flatten()
        {
            // raya entre palabras: trozo propio
            i += n;
        } else {
            // `nws+?` perezoso: termina en el primer guion de palabra o al final de la palabra.
            loop {
                i += 1;
                if i >= chars.len() || chars[i] == ' ' {
                    break;
                }
                // fin de palabra antes de una raya
                if is_word_punct(chars[i - 1]) && em_dash_at(&chars, i).is_some() {
                    break;
                }
                let h = i - 1; // ¿el último carácter consumido es un guion de palabra?
                if chars[h] == '-' {
                    let b2 = h >= 2 && is_letter(chars[h - 1]) && is_letter(chars[h - 2]);
                    let blhl = h >= 3
                        && is_letter(chars[h - 1])
                        && chars[h - 2] == '-'
                        && is_letter(chars[h - 3]);
                    let a = |k: usize| chars.get(k).copied();
                    let after = a(h + 1).is_some_and(is_letter)
                        && (a(h + 2).is_some_and(is_letter)
                            || (a(h + 2) == Some('-') && a(h + 3).is_some_and(is_letter)));
                    if (b2 || blhl) && after && h > start {
                        break;
                    }
                }
            }
        }
        out.push(chars[start..i].iter().collect());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn like_python() {
        assert_eq!(
            wrap(
                "Firmado digitalmente por PRUEBA PEREZ JUAN CARLOS FIR 12345678 hard",
                35
            ),
            [
                "Firmado digitalmente por PRUEBA",
                "PEREZ JUAN CARLOS FIR 12345678 hard"
            ]
        );
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("", 10), Vec::<String>::new());
        assert_eq!(wrap("Cargo: GG-OTIC-ABC", 12), ["Cargo: GG-", "OTIC-ABC"]);
    }
}
