# ZRA — roadmap

Version actuelle : **0.6.0**. Un numéro mineur par jalon (0.4, 0.5…) ; entre deux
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
- **0.6.1** : occasion du test update de bout en bout.

---

## Ouvert

### Distribution — re-run = upgrade

Relancer l'exe standalone d'une version plus récente que l'installée met
l'installée à jour (aujourd'hui il la lance telle quelle : la mise à jour
passe par le canal des releases). Réutiliser le swap de l'update (5.4) :
version du zip embarqué > version installée → poser en pending et appliquer
au prochain arrêt/redémarrage, sans inventer un second mécanisme.

### Distribution — accord utilisateur avant l'installation

Le stub écrit sur le disque sans accord explicite (extraction à
l'emplacement fixe). Un dialog natif minimal sur ce chemin-là seulement
(pas la redirection silencieuse, pas de frottement au lancement courant) :
`MessageBoxW` via `windows-sys` (déjà au projet) sous Windows,
`zenity`/`kdialog` en sous-processus sous Linux, repli « passer » en
headless (le homelab sans X ne peut pas demander). Tests réels par
plateforme à prévoir (mêmes postes que la validation tray 0.6).

---

## Planifié

### 0.6.1

Premier patch publié = occasion du **test update de bout en bout** :
install `v0.6.0` → `v0.6.1` → check → téléchargement → pending →
application au restart (swap Windows, exec Linux réels) ; auto-update en
arrière-plan (thread 24 h) sur une vraie installation.

### 0.7 — exe standalone, installation unique

Un seul fichier par plateforme : le tray avec l'archive app embarquée (footer
`ZRASTB01`), qui **installe** (extraction directe à l'emplacement fixe) puis
lance la copie installée ; instance déjà installée → relance de celle-ci (les
mises à jour passent par le canal des releases). **Plus de mode portable** :
la notion disparaît avec l'exe autoportant — la case d'installation à
l'onboarding et le bouton « Installer sur ce poste » de la console aussi,
l'état « layout app non installé » ne peut plus exister. Un seul asset de
release par plateforme (plus de zip, plus de binaire nu) ; l'update
télécharge l'exe standalone et relit son archive embarquée. Téléchargement
optionnel du tray par `npm run setup` supprimé avec l'asset nu.
Implémenté et testé en réel sur Windows (extraction à la cible, redirection
au second lancement, relance de bout en bout) — en attente de release.
