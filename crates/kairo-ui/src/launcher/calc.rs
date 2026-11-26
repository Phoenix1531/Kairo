//! The launcher's calculator: + − × ÷ % ^, brackets, pi and e, and a few
//! functions (sqrt, sin, cos, tan, ln, log, abs, round).

/// The value of `text` if it's a sum (and not just a number).
pub fn evaluate(text: &str) -> Option<f64> {
    let text = text.trim().trim_start_matches('=');
    let tokens = tokenize(text)?;
    // "42" or "pi" alone isn't a question.
    if tokens.len() < 2 {
        return None;
    }
    let mut parser = Parser { tokens, at: 0 };
    let value = parser.sum()?;
    (parser.at == parser.tokens.len() && value.is_finite()).then_some(value)
}

/// `value` as people write it: no trailing zeros, no -0, at most 10
/// decimals.
pub fn format(value: f64) -> String {
    if value.abs() >= 1e15 || (value != 0.0 && value.abs() < 1e-9) {
        return format!("{value:e}");
    }
    let text = format!("{:.10}", value);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".to_owned() } else { text.to_owned() }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f64),
    Op(char),
    Open,
    Close,
    Name(String),
}

fn tokenize(text: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' => i += 1,
            '0'..='9' | '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                tokens.push(Token::Num(chars[start..i].iter().collect::<String>().parse().ok()?));
            }
            '+' | '-' | '*' | '/' | '%' | '^' => {
                tokens.push(Token::Op(c));
                i += 1;
            }
            '×' | 'x' if !matches!(chars.get(i + 1), Some(c) if c.is_alphabetic()) && i > 0 => {
                tokens.push(Token::Op('*'));
                i += 1;
            }
            '÷' => {
                tokens.push(Token::Op('/'));
                i += 1;
            }
            '−' => {
                tokens.push(Token::Op('-'));
                i += 1;
            }
            '(' => {
                tokens.push(Token::Open);
                i += 1;
            }
            ')' => {
                tokens.push(Token::Close);
                i += 1;
            }
            c if c.is_alphabetic() => {
                let start = i;
                while i < chars.len() && chars[i].is_alphabetic() {
                    i += 1;
                }
                tokens.push(Token::Name(chars[start..i].iter().collect::<String>().to_lowercase()));
            }
            _ => return None,
        }
    }
    Some(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        while let Some(Token::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.at += 1;
            let rhs = self.product()?;
            value = if op == '+' { value + rhs } else { value - rhs };
        }
        Some(value)
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.unary()?;
        while let Some(Token::Op(op @ ('*' | '/' | '%'))) = self.peek().cloned() {
            self.at += 1;
            // "50%" on its own: a percentage.
            if op == '%' && !matches!(self.peek(), Some(Token::Num(_) | Token::Open | Token::Name(_))) {
                value /= 100.0;
                continue;
            }
            let rhs = self.unary()?;
            value = match op {
                '*' => value * rhs,
                '/' => value / rhs,
                _ => value % rhs,
            };
        }
        Some(value)
    }

    fn unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Token::Op('-')) => {
                self.at += 1;
                Some(-self.unary()?)
            }
            Some(Token::Op('+')) => {
                self.at += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.atom()?;
        if let Some(Token::Op('^')) = self.peek() {
            self.at += 1;
            // Right-associative: 2^3^2 = 2^9.
            return Some(base.powf(self.unary()?));
        }
        Some(base)
    }

    fn atom(&mut self) -> Option<f64> {
        match self.next()? {
            Token::Num(n) => Some(n),
            Token::Open => {
                let value = self.sum()?;
                (self.next()? == Token::Close).then_some(value)
            }
            Token::Name(name) => match name.as_str() {
                "pi" | "π" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                function => {
                    let x = self.atom()?;
                    Some(match function {
                        "sqrt" => x.sqrt(),
                        "sin" => x.sin(),
                        "cos" => x.cos(),
                        "tan" => x.tan(),
                        "ln" => x.ln(),
                        "log" => x.log10(),
                        "abs" => x.abs(),
                        "round" => x.round(),
                        _ => return None,
                    })
                }
            },
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates() {
        let cases = [
            ("2+3*4", "14"),
            ("(2+3)*4", "20"),
            ("2^3^2", "512"),
            ("-2^2", "-4"),
            ("10/4", "2.5"),
            ("7 % 3", "1"),
            ("200*15%", "30"),
            ("sqrt(16)+1", "5"),
            ("2 × 3 ÷ 4", "1.5"),
            ("3x4", "12"),
            ("0.1+0.2", "0.3"),
            ("=1-1", "0"),
            ("2pi", ""),
        ];
        for (text, want) in cases {
            assert_eq!(evaluate(text).map(format).unwrap_or_default(), want, "{text}");
        }
        for text in ["42", "pi", "firefox", "1/0", "(1+2", "2+", "hello world", "x2"] {
            assert_eq!(evaluate(text), None, "{text}");
        }
    }
}
