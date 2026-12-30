//! Images jointes aux checklists.
//!
//! Dans le fichier, une image est du Markdown standard, seule sur sa ligne (une ou
//! plusieurs par ligne, séparées par des espaces) :
//!
//! | Écrit dans le fichier | Sens |
//! |---|---|
//! | `![Tableau électrique](.images/3f9ac2e1b07d4a55.jpg)` | une image (légende entre crochets) |
//! | `![Avant](.images/a….jpg) ![Après](.images/b….jpg)` | plusieurs images côte à côte |
//! | `… <!-- noprint -->` en fin de ligne | visibles à l'écran, ni imprimées ni dans le PDF |
//!
//! Des lignes d'images qui se suivent forment une **galerie** (disposée en rangées).
//!
//! Champ à remplir : `- Photos {} <!-- images [icons] [describe] -->` ; les images choisies
//! par la personne qui remplit sont écrites dans les accolades, même syntaxe.
//! Les fichiers sont rangés dans le dossier caché `.images` à côté des listes : un nom par
//! contenu (empreinte), donc une même image n'est gardée qu'une fois pour tout le dossier.
//! Ce chemin relatif est lu par n'importe quel lecteur Markdown.

use std::collections::BTreeSet;

/// Dossier des images, à côté des listes (caché dans l'explorateur).
pub const DIR: &str = ".images";
/// Taille maximale d'une image jointe (le serveur refuse au-delà).
pub const MAX_BYTES: usize = 10 * 1024 * 1024;

/// Une image d'une ligne.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageRef {
    /// Légende (texte entre crochets ; peut être vide).
    pub alt: String,
    /// Chemin relatif au dossier de la liste (`.images/….jpg`) ou adresse.
    pub src: String,
}

/// Format accepté, d'après les premiers octets (jamais d'après le nom de fichier).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl Format {
    pub fn sniff(data: &[u8]) -> Option<Format> {
        if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Format::Png)
        } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Format::Jpeg)
        } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
            Some(Format::Gif)
        } else if data.len() > 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
            Some(Format::Webp)
        } else {
            None
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Gif => "gif",
            Format::Webp => "webp",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Format::Png => "image/png",
            Format::Jpeg => "image/jpeg",
            Format::Gif => "image/gif",
            Format::Webp => "image/webp",
        }
    }
}

/// Nom de fichier d'une image d'après son contenu (16 chiffres hexadécimaux + extension) :
/// la même image ajoutée deux fois n'est gardée qu'une fois. Empreinte FNV-1a 64 bits,
/// suffisante pour distinguer les images d'un dossier (ce n'est pas une signature).
pub fn file_name(data: &[u8], format: Format) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}{:08x}.{}", data.len() as u32, format.ext())
}

/// Taille d'un morceau d'envoi vers le serveur (`/api/image/part`) : petit pour qu'un
/// morceau passe toujours dans le délai d'une requête, même sur un réseau lent, et sous la
/// limite de taille des requêtes du serveur.
pub const CHUNK: usize = 192 * 1024;

/// Nom de stockage d'une image (`None` : format refusé). Il dépend seulement du contenu :
/// c'est aussi la clé d'un envoi par morceaux (reprise après une coupure, sans mélange).
pub fn upload_name(data: &[u8]) -> Option<String> {
    Format::sniff(data).map(|f| file_name(data, f))
}

/// Chemin écrit dans la liste pour un fichier du dossier des images.
pub fn src_of(name: &str) -> String {
    format!("{DIR}/{name}")
}

/// Nom de fichier sûr d'une image du dossier `.images` (`None` si `src` n'en est pas une :
/// adresse, autre dossier, `..`, caractères inattendus).
pub fn stored_name(src: &str) -> Option<&str> {
    let name = src.strip_prefix(DIR)?.strip_prefix('/')?;
    let ok = !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
        && !name.starts_with('.')
        && !name.contains("..");
    ok.then_some(name)
}

/// Images d'une ligne faite seulement d'images (marques de fin déjà retirées) ; `None` si
/// la ligne contient autre chose.
pub fn parse_line(content: &str) -> Option<Vec<ImageRef>> {
    let mut rest = content.trim();
    if !rest.starts_with("![") {
        return None;
    }
    let mut out = Vec::new();
    while !rest.is_empty() {
        let after = rest.strip_prefix("![")?;
        let close = after.find("](")?;
        let alt = &after[..close];
        let tail = &after[close + 2..];
        let end = tail.find(')')?;
        let src = tail[..end].trim();
        if alt.contains(['[', ']']) || src.is_empty() || src.contains(char::is_whitespace) {
            return None;
        }
        out.push(ImageRef { alt: alt.to_string(), src: src.to_string() });
        rest = tail[end + 1..].trim_start();
    }
    Some(out)
}

/// Ligne écrite pour des images (`indent` : début de ligne gardé, sous une tâche par ex.).
pub fn line(indent: &str, images: &[ImageRef], noprint: bool) -> String {
    let body = images.iter().map(|i| format!("![{}]({})", i.alt.replace(['[', ']', '\n', '\r'], " ").trim(), i.src)).collect::<Vec<_>>().join(" ");
    if noprint {
        format!("{indent}{body} {}", crate::markdown::NOPRINT)
    } else {
        format!("{indent}{body}")
    }
}

/// Images écrites dans la note d'un champ « images à joindre » (vide si aucune).
pub fn of_field(note: &str) -> Vec<ImageRef> {
    parse_line(note).unwrap_or_default()
}

/// Noms des fichiers du dossier `.images` utilisés par une liste (texte Markdown) : lignes
/// d'images et champs « images à joindre ».
pub fn referenced(markdown: &str) -> BTreeSet<String> {
    use crate::model::{FieldInput, LineKind};
    let doc = crate::markdown::parse(markdown);
    let mut out = BTreeSet::new();
    for l in &doc.lines {
        let refs = match &l.kind {
            LineKind::Images { images, .. } => images.clone(),
            LineKind::Item(it) if matches!(it.input, FieldInput::Images { .. }) => of_field(&it.note),
            _ => continue,
        };
        out.extend(refs.iter().filter_map(|i| stored_name(&i.src).map(str::to_string)));
    }
    out
}

/// Fichiers du dossier `.images` qu'aucune liste du dossier n'utilise plus (à supprimer).
/// `stored` : noms présents ; `lists` : textes Markdown des listes du dossier.
pub fn unused<'a>(stored: impl IntoIterator<Item = &'a str>, lists: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let used: BTreeSet<String> = lists.into_iter().flat_map(referenced).collect();
    stored.into_iter().filter(|n| !used.contains(*n)).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{parse, write};
    use crate::model::LineKind;

    #[test]
    fn image_lines_are_read_and_written_back_identically() {
        let src = "# Visite\n- [ ] Tableau\n  ![Tableau électrique](.images/aa11.jpg)\n![Avant](.images/b.png) ![Après](.images/c.png) <!-- noprint -->\nTexte ![pas seul](x.png)\n";
        let d = parse(src);
        assert_eq!(write(&d), src, "fichier relu puis réécrit à l'identique");
        match &d.lines[2].kind {
            LineKind::Images { images, noprint, indent } => {
                assert_eq!((images.len(), *noprint, indent.as_str()), (1, false, "  "));
                assert_eq!(images[0].alt, "Tableau électrique");
            }
            k => panic!("attendu des images : {k:?}"),
        }
        assert!(matches!(&d.lines[3].kind, LineKind::Images { images, noprint: true, .. } if images.len() == 2));
        assert!(matches!(d.lines[4].kind, LineKind::Text), "image au milieu d'un texte : texte ordinaire");
    }

    #[test]
    fn written_line_round_trips() {
        let imgs = vec![ImageRef { alt: "A [b]".into(), src: ".images/x.jpg".into() }];
        let l = line("  ", &imgs, true);
        assert_eq!(l, "  ![A  b](.images/x.jpg) <!-- noprint -->");
        assert!(matches!(crate::markdown::line_kind(&l), LineKind::Images { noprint: true, .. }));
    }

    #[test]
    fn names_are_stable_per_content_and_only_safe_names_are_stored() {
        let png = b"\x89PNG\r\n\x1a\nreste";
        assert_eq!(Format::sniff(png), Some(Format::Png));
        assert_eq!(Format::sniff(b"<svg>"), None, "SVG refusé (pourrait contenir du script)");
        let n = file_name(png, Format::Png);
        assert_eq!(n, file_name(png, Format::Png));
        assert!(n.ends_with(".png") && n.len() == 28);
        assert_eq!(stored_name(&src_of(&n)), Some(n.as_str()));
        for bad in ["../x.png", ".images/../x.png", ".images/.cache", ".images/a b.png", "https://x/a.png", "images/a.png"] {
            assert_eq!(stored_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn image_field_marks_and_its_images_round_trip() {
        use crate::model::{FieldInput, LineKind};
        let src = "- Photos {} <!-- images -->\n- Constat {![Fuite](.images/f1.jpg) ![](.images/f2.jpg)} <!-- images icons describe --> <!-- noprint -->\n";
        let d = parse(src);
        assert_eq!(write(&d), src);
        let LineKind::Item(it) = &d.lines[1].kind else { panic!() };
        assert_eq!(it.input, FieldInput::Images { icons: true, describe: true });
        assert!(it.noprint);
        assert_eq!(of_field(&it.note).len(), 2);
        let mut edited = d.clone();
        if let LineKind::Item(it) = &mut edited.lines[0].kind {
            it.note = line("", &[ImageRef { alt: "A".into(), src: ".images/n.png".into() }], false);
        }
        edited.lines[0].changed = true;
        assert!(write(&edited).starts_with("- Photos {![A](.images/n.png)} <!-- images -->"));
        assert!(referenced(src).contains("f2.jpg"), "images d'un champ comptées comme utilisées");
    }

    #[test]
    fn unused_images_are_those_no_list_of_the_folder_uses() {
        let a = "- [ ] x\n![](.images/keep1.jpg)\n";
        let b = "![](.images/keep2.png) ![](https://ailleurs/x.png)\n";
        let mut u = unused(["keep1.jpg", "keep2.png", "old.jpg"], [a, b]);
        u.sort();
        assert_eq!(u, vec!["old.jpg".to_string()]);
    }
}

