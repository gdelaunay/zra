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

### Distribution — exe standalone (piste, non planifié)

Un seul fichier par plateforme : le tray avec l'archive app embarquée.
Lancé tel quel → portable (extraction en cache/temp) ; « Installer sur ce
poste » → self-install comme aujourd'hui. Supprime l'étape « extraire le
zip » pour l'utilisateur moyen, et le piège de l'asset tray seul : un exe
nu téléchargé depuis la release ne trouve pas `app/` et sort en erreur
(« Racine ZRA introuvable ») — l'asset existe pour le flux `setup`, pas
pour le grand public. Piste technique : stub auto-extracteur Rust (crate
`zip` déjà au projet).

### Titres de threads non uniques (réouverture)

La recette `openThread` filtre le sidebar de Zed par le titre du thread et ouvre le premier résultat : quand plusieurs threads partagent le même titre par défaut (« New Agent Thread », agents qui ne nomment pas leurs threads), un autre peut s'ouvrir (`docs/fr/limitations.md`). À étudier : comment s'assurer que chaque thread ait un titre unique (renommage ACP, suffixe ou autre piste) même pour les agents qui ne supportent pas `session/set_title`.

### PWA — retouches

- **Reconnexion à l’ouverture de la PWA** : à la réouverture, l'app se croit
  déconnectée (le backoff est long car la coupure date de l'arrière-plan),
  affiche un callout « reconnexion en cours » trompeur et impose un
  rafraîchissement manuel. Reprendre proprement : reconnexion immédiate au
  retour au premier plan / focus, callout honnête, sans refresh manuel.
- **Tap mobile sur un thread** : un clic léger sélectionne le thread (état
  focused) sans l'ouvrir — viser la bascule sur `click`/tap franc plutôt que
  sur le pointerdown, ou ouvrir au tap.

---

## Planifié

### 0.6.1

Premier patch publié = occasion du **test update de bout en bout** :
install `v0.6.0` → `v0.6.1` → check → téléchargement → pending →
application au restart (swap Windows, exec Linux réels) ; auto-update en
arrière-plan (thread 24 h) sur une vraie installation.
