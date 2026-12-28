# Ce qui change

Satella Launcher est une **version modifiée de LarpMoreBetter 0.9.1**. Ce n'est pas la version officielle, et ses auteurs n'y sont pour rien.

Les temps donnés ici viennent d'une RTX 2060 6 Go. « Hors du jeu » veut dire mesuré avec un petit programme d'essai, pas pendant une partie.

## 1.0.0 (28 décembre 2026)

### Le launcher

- En français, avec un fond animé qui s'arrête dès qu'on lance le jeu.
- La carte **LOW SPEC** est choisie d'office. Elle met les réglages d'une RTX 2060 6 Go en 1080p : DLSS Performance, génération d'images FSR, ombres et reflets bas, foule et trafic à 40 %.
- Les mises à jour viennent de ce dépôt seulement.
- La préparation marche même si le dossier de l'utilisateur est un dépôt git, et ses trois outils n'ont plus besoin des bibliothèques Visual C++.

### Image

- **Objets lointains qui clignotent** (arbres, buissons, petits objets) sur les cartes NVIDIA : le pilote peut donner à un dessin les constantes d'un dessin plus ancien. LarpMoreBetter 0.8 s'en protégeait, le mode natif de la 0.9 avait perdu cette protection. Elle est remise dans tous les programmes graphiques. Cause très probable, à confirmer en jeu.
- Les fenêtres des immeubles lointains ne clignotent plus la nuit.
- Textures floues en jeu : la réserve de textures grandit tant que la carte et la RAM ont de la place, et les textures réduites redeviennent nettes plus tôt.
- La voiture du joueur garde des textures nettes, stickers compris.
- Lumière sur les processeurs à 8 cœurs : chaque morceau d'éclairage a son propre cadrage, un fil ne dessine plus avec celui d'un autre.
- Génération d'images FSR : la voiture ne bave plus sur la route, son ombre n'est plus dessinée deux fois, les bords de l'écran sont plus propres.

### Blocages

- Blocages de 0,5 à 2 secondes : le fil de chargement est réveillé dès que le jeu l'attend, au lieu de dormir après chaque texture refusée.
- Chargements quand la carte est pleine : la réserve de textures rend la place qui manque, par paquets de 128 Mo.
- Traces au sol (sable, boue, herbe) : le jeu relit une petite carte de ces traces. Il attendait que la carte graphique finisse tout son travail, 28 ms en moyenne. Il n'attend plus que ce dessin-là.
- Mémoire ajoutée ou rendue à côté du dessin, sans arrêter la carte.

### Cinématiques et scènes avec du monde

- Les données qui déforment les visages et les corps (4,4 Mo par personnage) restent dans la mémoire de la carte. Seuls les octets qui changent traversent. Hors du jeu, pour six personnages : 0,46 ms au lieu de 6,6 à 9,4.
- Les textures que le jeu jette puis redemande aussitôt sont gardées sous la main (64 Mo), au lieu d'être refaites.

### Mémoire

- Sur les PC de 16 Go ou moins, moins de réserves gardées pour rien.
- Blocs plus petits pour le ray tracing et la géométrie (environ 110 Mo de moins sur la carte).
- Interface à la taille de la fenêtre au lieu de la 4K (47 Mo de moins).
- Listes du pilote NVIDIA libérées par groupes de 16.

### Travail de la carte graphique

- Cinq calculs du jeu réécrits à la main : trois de la lumière (32 à 42 % de temps en moins hors du jeu) et deux tris d'objets (12 et 29 %).
- Petites tables de dessin rangées dans la mémoire de la carte.
- Ray tracing : le plan des objets est refait quand leur liste s'est décalée, comme sur la console. Le retoucher rendait les rayons 1,1 à 10 fois plus lents hors du jeu.
- Textures envoyées pendant le jeu à côté du dessin, qui ne les attend plus.
- Remises à zéro faites par la carte elle-même.
- Génération FSR : recherche des mouvements réécrite, mêmes résultats (0,47 ms au lieu de 0,70 hors du jeu), et assemblage moins cher.
- Textures lues dans l'ordre où le jeu les attend.

### Pas livré

- Ray Reconstruction : il manque `sl.dlss_d.dll` (NVIDIA). Le reste de DLSS marche, cette option reste sans effet.
- La version du moteur faite pour les processeurs AMD Zen 5. La version normale tourne dessus.

### En plus

- F10 > Graphics > Advanced : densité de la foule et du trafic, de 0 à 150 %, en direct.
- Le journal (`logs\play.log.err`) fait un bilan chaque minute, et note ce que le jeu attendait quand aucune image ne sort pendant 0,4 seconde. Rien n'est envoyé.

## Couper un changement

Dans `lmb.toml`, sous `[overrides]`, ajouter la ligne voulue :

| Ligne | Ce qu'elle coupe |
|---|---|
| `LARP_STREAM_LOADING_FULL = "0"` | réserve de textures pendant les chargements |
| `LARP_STREAM_FLOAT = "0"` | réserve de textures qui grandit en jeu |
| `LARP_WINDOW_FENCE = "0"` | fenêtres la nuit |
| `LARP_WINDOW_FENCE_ONCE = "0"` | un seul arrêt de la carte pour toutes les fenêtres |
| `LARP_PLAYER_CAR_TEXTURES = "0"` | textures de la voiture du joueur |
| `LARP_LIGHTING_OWN_VIEWPORTS = "0"` | un cadrage par fil d'éclairage |
| `LARP_FG_CAR_FIX = "0"` | traînée et ombre de la voiture (FSR) |
| `LARP_FG_EDGE_FIX = "0"` | bords de l'écran (FSR) |
| `LARP_FG_FAST_FLOW = "0"` | recherche des mouvements réécrite (FSR) |
| `LARP_TRAIL_READ_BEHIND = "0"` | traces au sol lues sans attendre |
| `LARP_MAPS_ON_COPY_QUEUE = "0"` | mémoire ajoutée à côté du dessin |
| `LARP_UNMAPS_ON_COPY_QUEUE = "0"` | mémoire rendue à côté du dessin |
| `LARP_TEXTURES_ON_COPY_QUEUE = "0"` | textures envoyées à côté du dessin |
| `LARP_CHARGRAPH_NEAR = "0"` | visages gardés dans la carte |
| `LARP_KEPT_FLOOR_MB = "0"` | textures gardées sous la main |
| `LARP_LEAN_RAM = "0"` | petites réserves en RAM |
| `LARP_UI_PLANE_REDUCE = "0"` | interface à la taille de la fenêtre |
| `LARP_CARD_TABLES = "0"` | petites tables dans la carte |
| `LARP_PTLAS_SAME_LIST = "0"` | plan du ray tracing refait |
| `LARP_ZERO_STORES = "0"` | remises à zéro par la carte |
| `LARP_REWRITTEN_SHADERS = "0"` | calculs réécrits |
| `LARP_DSTORAGE_BARRIER_PRIO = "0"` | ordre de lecture des textures |
| `LARP_STALL_WATCH = "0"` | témoin de blocage |
| `LARP_MINUTE_REPORT = "0"` | bilan chaque minute |
