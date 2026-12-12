# ZRA — roadmap

Version actuelle : **0.7.2**. Un numéro mineur par jalon (0.4, 0.5…) ; entre deux
jalons, un numéro de correctif (0.5.1…) pour un lot retenu — corrections comme
petites fonctions — quand ce lot est fini. L'historique est dans `CHANGELOG.md`.

Release d'un jalon : `npm test` vert ; version bumpée (`package.json`,
`package-lock.json`, `zra-tray/Cargo.toml` — le gate CI exige tag == cette
version, README bilingues) ; `CHANGELOG.md` et `CHANGELOG.en.md`
datés, avec le hash du commit de référence ; ROADMAP à jour ; puis commit
`chore(release)` et tag `v0.x.0` poussé. **Soigner le message du commit
taggé** : une ou deux phrases de description du jalon + « See CHANGELOG.md »
— la forge s'en sert comme body de la release (pas de body posé par la CI).

- **0.4 — audit, sécurité, conformité à Zed** (fait — comparaison au code de Zed, constats en réel ; voir `CHANGELOG.md`) ;
- **0.5 — coller au panneau agent de Zed** (fait — retouches d'interface, recopie du panel ; voir `CHANGELOG.md`) ;
- **0.5.1 — threads** (fait — renommer/supprimer par ACP, titre éditable, push ; voir `CHANGELOG.md`) ;
- **0.5.2 — composer** (fait — commandes `/`, mentions `@`, icônes de fichiers ; voir `CHANGELOG.md`) ;
- **0.5.3 — tous les threads par le shim** (fait — entrée d'origine shimée par preload node, threads anciens compris ; voir `CHANGELOG.md`) ;
- **0.5.4 — relais HTTPS** (fait — la PWA servie avec un relais, plus de proxy par poste ; voir `CHANGELOG.md`) ;
- **0.6 — `zra-tray`** (fait — tray natif deux modes, distribution binaire, tests réels sur les quatre plateformes ; voir `CHANGELOG.md`) ;
- **0.7 — exe standalone** (fait — un seul asset d'installation par plateforme, fin du mode portable, re-run = upgrade ; update 0.6.0 → 0.7.0 validée en réel, zip de compat rattaché ; voir `CHANGELOG.md`) ;
- **0.7.1** (fait — bit exécutable des extractions zip sous Linux, zip de compat rattaché par la CI ; voir `CHANGELOG.md`) ;
- **0.7.2** (fait — canal dev, retour au stable, remplacement propre de `app/` à l'update ; voir `CHANGELOG.md`) ;

---

## Ouvert

### Distribution — accord utilisateur avant l'installation

Le stub écrit sur le disque sans accord explicite (extraction à
l'emplacement fixe). Un dialog natif minimal sur ce chemin-là seulement
(pas la redirection silencieuse, pas de frottement au lancement courant) :
`MessageBoxW` via `windows-sys` (déjà au projet) sous Windows,
`zenity`/`kdialog` en sous-processus sous Linux, repli « passer » en
headless (le homelab sans X ne peut pas demander). Tests réels par
plateforme à prévoir (mêmes postes que la validation tray 0.6).

---

### Update : aucun retour pendant la vérification et le téléchargement

Vu en réel lors de la migration 0.6.0 → 0.7.0 : la vérification (jusqu'à
20 s par forge) et le téléchargement (jusqu'à 300 s) laissent la console
muette — aucun statut « vérification… » / « téléchargement… », l'UI
semble bloquée. Piste : état en cours affiché sur la ligne updates,
propagé par le thread de check (`update.rs`).
