//! Tests de robustesse : le chargeur et les API Win32 de Winlux face à des
//! entrées hostiles ou absurdes.
//!
//! - `pe_abime` : images PE volontairement abîmées (en-têtes incohérents,
//!   tailles et décalages faux, tables d'imports, d'exports, de relocations
//!   et de ressources corrompues), PE32 et PE32+, générées à partir d'une
//!   graine fixe pour rejouer un cas.
//! - `bornes_api` : valeurs limites envoyées aux fonctions exportées
//!   (pointeurs nuls, tailles énormes, chaînes non terminées, poignées
//!   invalides), avec des tampons bordés d'une page interdite qui révèlent
//!   la moindre lecture ou écriture hors limites.
//!
//! Chaque cas tourne dans un processus fils (`isolement`) : un plantage,
//! une panique ou un blocage est rapporté avec sa graine au lieu d'arrêter
//! toute la suite. Lancer de préférence avec `--test-threads=1` : un fork
//! pris pendant qu'un autre test tient un verrou peut bloquer le fils, et
//! le cas serait compté comme un blocage.
//!
//! ```text
//! cargo test -p winlux robustesse -- --test-threads=1
//! ```
#![cfg(test)]

pub mod bornes_api;
pub mod isolement;
pub mod pe_abime;
