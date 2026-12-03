//! Comptes du serveur et droits par dossier.
//!
//! - Un **compte** a un nom unique, une empreinte de mot de passe (Argon2id, jamais le mot de
//!   passe), des groupes, et des droits par dossier.
//! - Un **groupe** porte des droits par dossier, partagés par ses membres.
//! - Un droit vaut pour le dossier indiqué et tout ce qu'il contient ; le dossier le plus
//!   précis l'emporte (« Clients » = Lire, « Clients/ACME » = Collaborer). Entre le compte et
//!   ses groupes, le droit le plus élevé l'emporte. Un administrateur peut tout faire.
//!
//! Enregistré dans `<données>/server/accounts.toml` (aucun mot de passe en clair).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Droits, du plus faible au plus fort (l'ordre compte : chaque droit comprend les précédents).
///
/// Un fichier du dossier partagé est soit un **modèle** (par défaut), soit une **liste
/// partagée** (voir `shares`). Utiliser un modèle en fait une copie personnelle : l'original
/// ne change pas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Right {
    /// Voir les modèles et les listes, sans rien changer.
    Read,
    /// Partir d'un modèle : copie personnelle, remplie dans son espace.
    Use,
    /// Remplir les listes partagées (travail à plusieurs). Ancien nom : `fill`.
    #[serde(alias = "fill")]
    Collaborate,
    /// Créer des dossiers, des listes et des modèles. Ancien nom : `edit`.
    #[serde(alias = "edit")]
    Create,
    /// Changer les modèles d'origine, les partager ou en refaire des modèles.
    EditTemplates,
    /// Tout.
    Manage,
}

impl Right {
    pub const ALL: [Right; 6] = [Right::Read, Right::Use, Right::Collaborate, Right::Create, Right::EditTemplates, Right::Manage];

    pub fn key(self) -> &'static str {
        match self {
            Right::Read => "right.read",
            Right::Use => "right.use",
            Right::Collaborate => "right.collaborate",
            Right::Create => "right.create",
            Right::EditTemplates => "right.edit_templates",
            Right::Manage => "right.manage",
        }
    }

    /// Explication courte du droit (légende de l'éditeur des droits).
    pub fn help_key(self) -> &'static str {
        match self {
            Right::Read => "right.read_help",
            Right::Use => "right.use_help",
            Right::Collaborate => "right.collaborate_help",
            Right::Create => "right.create_help",
            Right::EditTemplates => "right.edit_templates_help",
            Right::Manage => "right.manage_help",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    pub password_hash: String,
    #[serde(default)]
    pub admin: bool,
    #[serde(default)]
    pub groups: Vec<String>,
    /// Dossier (chemin relatif, `""` = racine) → droit.
    #[serde(default)]
    pub rights: BTreeMap<String, Right>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    #[serde(default)]
    pub rights: BTreeMap<String, Right>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Accounts {
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub groups: Vec<Group>,
}

/// Provenance d'un droit effectif.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Compte administrateur : tous les droits.
    Admin,
    /// Droit donné explicitement au compte.
    Account,
    /// Droit reçu d'un groupe dont le compte est membre.
    Group(String),
}

/// Nom de compte ou de groupe valide : lettres, chiffres, `.`, `-`, `_`, 1 à 64 caractères.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 64 && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Normalise un chemin de dossier pour les droits : segments séparés par `/`, sans `/` au bord.
pub fn norm_folder(path: &str) -> String {
    path.split(['/', '\\']).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("/")
}

/// Droit d'une table pour `path` : celui du dossier le plus précis qui le contient.
fn rule_for(rights: &BTreeMap<String, Right>, path: &str) -> Option<(usize, Right)> {
    let path = norm_folder(path);
    rights
        .iter()
        .filter_map(|(folder, r)| {
            let f = norm_folder(folder);
            let contains = f.is_empty() || path == f || path.starts_with(&format!("{f}/"));
            contains.then_some((if f.is_empty() { 0 } else { f.split('/').count() }, *r))
        })
        .max_by_key(|(depth, _)| *depth)
}

impl Accounts {
    pub fn load(data_dir: &Path) -> Self {
        std::fs::read_to_string(Self::file(data_dir)).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        let path = Self::file(data_dir);
        std::fs::create_dir_all(path.parent().unwrap_or(data_dir)).map_err(|e| e.to_string())?;
        let text = toml::to_string(self).map_err(|e| e.to_string())?;
        crate::document::write_atomic(&path, &text).map_err(|e| e.to_string())
    }

    fn file(data_dir: &Path) -> PathBuf {
        data_dir.join("server").join("accounts.toml")
    }

    pub fn find(&self, name: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.name.eq_ignore_ascii_case(name))
    }

    /// Droit effectif d'un compte sur un chemin (dossier ou liste), ou `None` : aucun accès.
    pub fn right(&self, account: &str, path: &str) -> Option<Right> {
        self.explain(account, path).map(|(r, _)| r)
    }

    /// Droit effectif et sa provenance (administrateur, droit propre au compte, ou groupe).
    /// Le dossier le plus précis l'emporte ; à précision égale, le droit le plus élevé
    /// (le droit propre au compte gagne une égalité parfaite).
    pub fn explain(&self, account: &str, path: &str) -> Option<(Right, Source)> {
        let a = self.find(account)?;
        if a.admin {
            return Some((Right::Manage, Source::Admin));
        }
        let mut rules: Vec<(usize, Right, Source)> = rule_for(&a.rights, path).into_iter().map(|(d, r)| (d, r, Source::Account)).collect();
        for g in self.groups_of(a) {
            rules.extend(rule_for(&g.rights, path).map(|(d, r)| (d, r, Source::Group(g.name.clone()))));
        }
        let depth = rules.iter().map(|(d, _, _)| *d).max()?;
        let best = rules.iter().filter(|(d, _, _)| *d == depth).map(|(_, r, _)| *r).max()?;
        rules.into_iter().find(|(d, r, _)| *d == depth && *r == best).map(|(_, r, src)| (r, src))
    }

    /// Noms des groupes (existants) dont le compte est membre.
    pub fn group_names_of(&self, account: &str) -> Vec<String> {
        self.find(account).map(|a| self.groups_of(a).map(|g| g.name.clone()).collect()).unwrap_or_default()
    }

    /// Droit donné **explicitement** (au compte ou à ses groupes) sur un chemin, sans compter
    /// le rôle d'administrateur.
    pub fn explicit_right(&self, account: &str, path: &str) -> Option<Right> {
        let a = self.find(account)?;
        let mut rules: Vec<(usize, Right)> = rule_for(&a.rights, path).into_iter().collect();
        for g in self.groups_of(a) {
            rules.extend(rule_for(&g.rights, path));
        }
        let depth = rules.iter().map(|(d, _)| *d).max()?;
        rules.into_iter().filter(|(d, _)| *d == depth).map(|(_, r)| r).max()
    }

    /// Groupes dont le compte est membre.
    fn groups_of<'a>(&'a self, a: &'a Account) -> impl Iterator<Item = &'a Group> + 'a {
        self.groups.iter().filter(move |g| a.groups.iter().any(|n| n.eq_ignore_ascii_case(&g.name)))
    }

    /// Droits effectifs d'un compte sur chaque dossier cité par ses droits ou ceux de ses
    /// groupes (pour le résumé de la page Serveur), par dossier.
    pub fn effective(&self, account: &str) -> Vec<(String, Right, Source)> {
        let Some(a) = self.find(account) else { return Vec::new() };
        let mut folders: Vec<String> = a.rights.keys().map(|f| norm_folder(f)).collect();
        for g in self.groups_of(a) {
            folders.extend(g.rights.keys().map(|f| norm_folder(f)));
        }
        folders.sort();
        folders.dedup();
        folders.into_iter().filter_map(|f| self.explain(account, &f).map(|(r, s)| (f, r, s))).collect()
    }

    /// Dossier déplacé (`old` → `new`) : les droits sur lui et ses sous-dossiers suivent.
    /// Renvoie `true` si un droit a changé.
    pub fn rebase_folders(&mut self, old: &str, new: &str) -> bool {
        let mut changed = false;
        let maps = self.accounts.iter_mut().map(|a| &mut a.rights).chain(self.groups.iter_mut().map(|g| &mut g.rights));
        for rights in maps {
            let moved: Vec<(String, String)> = rights.keys().filter_map(|k| super::reconcile::rebase(&norm_folder(k), old, new).map(|n| (k.clone(), n))).collect();
            for (k, n) in moved {
                if let Some(r) = rights.remove(&k) {
                    rights.insert(n, r);
                    changed = true;
                }
            }
        }
        changed
    }

    /// Renomme un groupe (et l'appartenance de ses membres) ; erreur si le nom est invalide
    /// ou déjà pris.
    pub fn rename_group(&mut self, old: &str, new: &str) -> Result<(), String> {
        let new = new.trim();
        if !valid_name(new) {
            return Err("name".into());
        }
        if !old.eq_ignore_ascii_case(new) && self.groups.iter().any(|g| g.name.eq_ignore_ascii_case(new)) {
            return Err("exists".into());
        }
        let Some(g) = self.groups.iter_mut().find(|g| g.name.eq_ignore_ascii_case(old)) else { return Err("name".into()) };
        g.name = new.to_string();
        for a in &mut self.accounts {
            for n in &mut a.groups {
                if n.eq_ignore_ascii_case(old) {
                    *n = new.to_string();
                }
            }
        }
        Ok(())
    }

    /// Ajoute ou retire un compte d'un groupe.
    pub fn set_member(&mut self, account: &str, group: &str, member: bool) {
        if let Some(a) = self.accounts.iter_mut().find(|a| a.name.eq_ignore_ascii_case(account)) {
            a.groups.retain(|n| !n.eq_ignore_ascii_case(group));
            if member {
                a.groups.push(group.to_string());
            }
        }
    }

    /// Supprime un groupe et l'appartenance de ses membres.
    pub fn remove_group(&mut self, group: &str) {
        self.groups.retain(|g| !g.name.eq_ignore_ascii_case(group));
        for a in &mut self.accounts {
            a.groups.retain(|n| !n.eq_ignore_ascii_case(group));
        }
    }

    /// Vérifie un mot de passe ; renvoie le nom exact du compte.
    pub fn login(&self, name: &str, password: &str) -> Option<String> {
        let a = self.find(name)?;
        rusty_server::auth::verify_password(password, &a.password_hash).then(|| a.name.clone())
    }

    /// Crée ou remplace le mot de passe d'un compte.
    pub fn set_password(&mut self, name: &str, password: &str) -> Result<(), String> {
        if !valid_name(name) {
            return Err("name".into());
        }
        if password.chars().count() < rusty_server::auth::MIN_PASSWORD {
            return Err("password".into());
        }
        let hash = rusty_server::auth::hash_password(password)?;
        match self.accounts.iter_mut().find(|a| a.name.eq_ignore_ascii_case(name)) {
            Some(a) => a.password_hash = hash,
            None => self.accounts.push(Account { name: name.into(), password_hash: hash, ..Default::default() }),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Accounts {
        let mut acc = Accounts::default();
        acc.set_password("alice", "mot-de-passe-long").unwrap();
        acc.set_password("bob", "mot-de-passe-long").unwrap();
        acc.set_password("admin", "mot-de-passe-long").unwrap();
        acc.accounts[2].admin = true;
        acc.accounts[0].rights.insert("Clients".into(), Right::Read);
        acc.accounts[0].rights.insert("Clients/ACME".into(), Right::Collaborate);
        acc.accounts[1].groups.push("techniciens".into());
        acc.groups.push(Group { name: "techniciens".into(), rights: BTreeMap::from([("".into(), Right::Read), ("Interventions".into(), Right::Create)]) });
        acc
    }

    #[test]
    fn most_precise_folder_wins() {
        let a = sample();
        assert_eq!(a.right("alice", "Clients/Autre/liste.md"), Some(Right::Read));
        assert_eq!(a.right("alice", "Clients/ACME/audit.md"), Some(Right::Collaborate));
        assert_eq!(a.right("alice", "Clients/ACMEX/audit.md"), Some(Right::Read), "préfixe de nom, pas de dossier");
        assert_eq!(a.right("alice", "Interne/x.md"), None);
    }

    #[test]
    fn groups_and_admin() {
        let a = sample();
        assert_eq!(a.right("bob", "partout.md"), Some(Right::Read));
        assert_eq!(a.right("bob", "Interventions/2026/01.md"), Some(Right::Create));
        assert!(a.right("bob", "Clients/x.md") < Some(Right::Collaborate));
        assert_eq!(a.right("ADMIN", "n/importe/ou.md"), Some(Right::Manage));
        assert_eq!(a.right("inconnu", "x.md"), None);
    }

    #[test]
    fn effective_rights_say_where_they_come_from() {
        let mut a = sample();
        // Bob : droit de groupe partout, plus un droit propre plus précis.
        a.accounts[1].rights.insert("Interventions/Urgent".into(), Right::Read);
        assert_eq!(a.explain("bob", "Interventions/x.md"), Some((Right::Create, Source::Group("techniciens".into()))));
        assert_eq!(a.explain("bob", "Interventions/Urgent/x.md"), Some((Right::Read, Source::Account)), "le plus précis gagne");
        assert_eq!(a.explain("admin", "x"), Some((Right::Manage, Source::Admin)));
        assert_eq!(a.explicit_right("admin", "x"), None, "le rôle d'administrateur n'est pas un droit explicite");
        assert_eq!(a.explicit_right("bob", "Interventions/x.md"), Some(Right::Create));
        let eff = a.effective("bob");
        assert_eq!(eff.iter().map(|(f, r, _)| (f.as_str(), *r)).collect::<Vec<_>>(), [("", Right::Read), ("Interventions", Right::Create), ("Interventions/Urgent", Right::Read)]);
        // Renommer un groupe garde ses membres ; le supprimer les retire.
        a.rename_group("techniciens", "techs").unwrap();
        assert_eq!(a.explain("bob", "Interventions/x.md").unwrap().1, Source::Group("techs".into()));
        assert_eq!(a.rename_group("techs", "../x"), Err("name".into()));
        a.set_member("alice", "techs", true);
        assert_eq!(a.right("alice", "Interventions/x.md"), Some(Right::Create));
        a.remove_group("techs");
        assert!(a.accounts.iter().all(|x| x.groups.is_empty()));
    }

    #[test]
    fn old_right_names_are_read() {
        let a: Accounts = toml::from_str("[[accounts]]
name = \"x\"
password_hash = \"h\"
[accounts.rights]
A = \"fill\"
B = \"edit\"
C = \"edit_templates\"
").unwrap();
        let r = &a.accounts[0].rights;
        assert_eq!((r["A"], r["B"], r["C"]), (Right::Collaborate, Right::Create, Right::EditTemplates));
        assert!(Right::Use > Right::Read && Right::Manage > Right::EditTemplates);
    }

    #[test]
    fn passwords_and_names_are_checked() {
        let mut a = sample();
        assert_eq!(a.login("Alice", "mot-de-passe-long").as_deref(), Some("alice"));
        assert!(a.login("alice", "faux").is_none());
        assert_eq!(a.set_password("x", "court"), Err("password".into()));
        assert_eq!(a.set_password("../x", "mot-de-passe-long"), Err("name".into()));
        assert!(!a.accounts.iter().any(|x| x.password_hash.contains("mot-de-passe")));
    }

    #[test]
    fn saved_and_loaded() {
        let dir = std::env::temp_dir().join(format!("rcl_acc_{}", std::process::id()));
        let a = sample();
        a.save(&dir).unwrap();
        assert_eq!(Accounts::load(&dir), a);
        let _ = std::fs::remove_dir_all(dir);
    }
}
