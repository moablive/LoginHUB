//! Máscaras e validação do formulário. Duplicam o que a API já valida, de propósito: aqui é conveniência (erro na hora, sem round-trip), lá é segurança.

pub fn apenas_digitos(v: &str) -> String {
    v.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// (11) 98765-4321 ou (11) 5555-4444, montada enquanto digita.
pub fn mascara_telefone(v: &str) -> String {
    let mut d = apenas_digitos(v);
    d.truncate(11);
    if d.len() <= 2 {
        return d;
    }
    let (ddd, resto) = d.split_at(2);
    let corte = if d.len() <= 10 { 4 } else { 5 };
    if resto.len() > corte {
        format!("({ddd}) {}-{}", &resto[..corte], &resto[corte..])
    } else {
        format!("({ddd}) {resto}")
    }
}

/// `^[^\s@]+@[^\s@]+\.[^\s@]{2,}$` sobre o texto sem as pontas.
pub fn email_valido(v: &str) -> bool {
    let s = v.trim();
    let Some((local, dominio)) = s.split_once('@') else { return false };
    if local.is_empty() || dominio.contains('@') || s.chars().any(char::is_whitespace) {
        return false;
    }
    let cs: Vec<char> = dominio.chars().collect();
    // Algum ponto, que não seja o primeiro caractere do domínio, com ao menos 2 caracteres depois.
    (1..cs.len()).any(|i| cs[i] == '.' && cs.len() - i - 1 >= 2)
}

pub fn telefone_valido(v: &str) -> bool {
    let n = apenas_digitos(v).len();
    (10..=11).contains(&n)
}

pub fn nome_valido(v: &str) -> bool {
    let n = v.trim();
    n.chars().count() >= 3 && n.split_whitespace().count() >= 2
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn telefone() {
        assert_eq!(mascara_telefone("1"), "1");
        assert_eq!(mascara_telefone("11"), "11");
        assert_eq!(mascara_telefone("119"), "(11) 9");
        assert_eq!(mascara_telefone("1155554"), "(11) 5555-4");
        assert_eq!(mascara_telefone("1155554444"), "(11) 5555-4444");
        assert_eq!(mascara_telefone("11987654321"), "(11) 98765-4321");
        assert_eq!(mascara_telefone("(11) 98765-43219999"), "(11) 98765-4321");
    }

    #[test]
    fn validacoes() {
        assert!(email_valido(" a@b.co ") && !email_valido("a@b.c") && !email_valido("a b@c.com") && !email_valido("a@@b.com") && !email_valido("a@.com"));
        assert!(nome_valido("Ana Lima") && !nome_valido("Ana") && !nome_valido("  "));
        assert!(telefone_valido("(11) 5555-4444") && !telefone_valido("119"));
    }
}
