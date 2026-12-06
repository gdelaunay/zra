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

### Thread ouvert pendant une génération : « hors ligne » clignotant

Signalé en 0.6.0 (version du poste à confirmer) sur le poste `fractal`, avec des
threads en cours de génération côté agent. À l'ouverture d'un de ces threads, la
PWA affiche « Chargement de l'historique (session/load)… » puis « fractal hors
ligne » en erreur, et clignote entre les deux. **Ne touche que les threads longs**
— un thread long qui fonctionne par ailleurs ne bouge pas, et le réseau n'est pas
en cause : le poste n'est pas réellement injoignable, c'est autre chose. Piste
principale : le rejeu d'un historique volumineux (une seule trame `history`
très grosse, ou `session/load` qui relance l'agent) — à vérifier avec le journal
du daemon au moment du clignotement, et en regardant ce que voit le client
(fermeture de socket côté relais ? trame unique trop grosse ? heartbeat `ping`
15 s / `pong` 6 s qui conclut à une coupure alors que la connexion tient ?).

### Nouveau thread : avertissement « Session ouverte dans… » erroné

Vu en 0.6.0 : thread créé depuis la PWA sur le projet `domofrance\Mailbot_Domofrance`. Côté Zed, le thread est bien créé dans ce projet (encore en « loading »), mais la PWA affiche le callout `zra/notice` « Session ouverte dans …\pp-toolkit, pas dans …\domofrance\Mailbot_Domofrance ». Le `cwd` vient de la session neuve vue par le shim (`ZedControl.newThread`, `zra-daemon/zed/control.js`) ; piste à vérifier : la ligne brouillon (sans `session_id`) est rattachée à la **dernière session neuve** de l'agent, qui peut être une autre session (pp-toolkit) que celle du thread encore en chargement — auquel cas le rattachement lui-même serait faux, pas seulement l'avertissement. Contexte : la commande de création a mis du temps à arriver dans Zed. L'attente (30 s, `zedControl.timeoutMs`) prend la première session neuve de l'agent, sans regarder son dossier : plus Zed tarde, plus une autre session a le temps de passer devant. Piste de correction : n'accepter qu'une session neuve dont le `cwd` correspond au projet demandé.

### Images dans le corps des messages agents

Un message agent qui contient `![alt](…)` doit afficher l'image dans la PWA, pas
le markdown brut. Deux sources à gérer : URL externe (`https://…`) et image
inline en base 64 (`data:image/png;base64,…`, cas d'un agent qui rend une capture
ou un schéma). Reste à trancher : taille maximale des data URI côté client et
côté relais (trame `message`/`history`), et ce qu'on affiche quand l'URL externe
ne charge pas.

---

## Planifié

### 0.6.1

Premier patch publié = occasion du **test update de bout en bout** :
install `v0.6.0` → `v0.6.1` → check → téléchargement → pending →
application au restart (swap Windows, exec Linux réels) ; auto-update en
arrière-plan (thread 24 h) sur une vraie installation.
