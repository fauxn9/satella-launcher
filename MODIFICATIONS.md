# Ce qui change

Satella Launcher est une **version modifiée de LarpMoreBetter 0.9.1**. Ce n'est pas la version officielle, et ses auteurs n'y sont pour rien.

Les temps donnés ici viennent d'une RTX 2060 6 Go. « Hors du jeu » veut dire mesuré avec un petit programme d'essai, pas pendant une partie.

## 1.1.0 (2 janvier 2027)

Cette version enlève les raccourcis hérités de LarpMoreBetter 0.9.1 qui changeaient ce que le jeu dessine ou calcule. Elle corrige aussi des défauts d'image, protège de plantages connus et allège le travail de la carte graphique. Tout est vérifié hors du jeu sur une RTX 2060. Rien n'a été essayé sur une carte AMD ou Intel.

### Image

- **Arbres, buissons et objets lointains qui apparaissent et disparaissent** : le jeu les trie par groupes de 64. Sur PC un groupe tourne en deux moitiés, et la première pouvait partir avant que l'autre ait fini son compte. Elles s'attendent maintenant, dans six calculs. C'est une autre cause que celle corrigée dans la 1.0.0.
- **Plantes et petits objets qui disparaissent pendant une image**, au bord de la zone que le jeu dessine en détail. Il calcule les coins lointains de cette zone en simple précision : ils sautaient de centaines d'unités d'une image à l'autre, même sans bouger. Ils sont recalculés en double précision, à huit endroits de son code.
- **Petits carrés sous les impacts, le sang et le feu** : deux calculs qui rangent ces taches par carreaux mélangeaient les carreaux de deux moitiés de groupe.
- **Carrés sombres de 16 points de côté** dans les ombres du soleil : deux calculs écrivaient par-dessus la moitié d'un octet de leur voisin.
- **Reflets** : leur grain restait figé au lieu de changer à chaque image.
- **Effets** (fumée, étincelles) : le calcul qui choisit ceux à dessiner ne lit plus au-delà de sa liste.
- **Lumière des pièces** qui monte et descend toute seule, petites choses brillantes qui clignotent : les rayons de la lumière qui rebondit sur les murs étaient tirés avec les mêmes nombres toutes les 32 images. Le compte va maintenant jusqu'à 65 536.
- **Étagères des magasins** : la lumière clignotait autour des casquettes et des sacs, que le jeu croyait en mouvement.
- **Bords des feuilles, cheveux, fondus** : le motif de points qui les dessine se répétait toutes les 8 images, et il en restait des traces avec DLSS. Il va jusqu'à 64.
- **Arbres** : le passage du modèle 3D à l'image plate se fait sur 10 m au lieu de 5, et deux fois plus doucement au loin.
- **Câbles électriques** : ils gardent leur largeur au loin.
- **Vagues au bord de l'eau** : elles avancent à la vraie vitesse, quel que soit le temps que prend une image.
- **Pluie** (correction de la pluie) : elle attend que le temps ait vraiment changé, puis monte et baisse en douceur.
- **Lampes** : quand il y en a beaucoup à l'écran, deux d'entre elles dessinaient leurs ombres au même endroit. L'une s'éteignait, ou prenait les ombres de l'autre. Chacune a sa place.
- **Vitres et eau** : une vitre dessinée après l'eau était noire. On voit ce qu'il y a derrière.
- **Ombres en ray tracing** : sur un objet qui vient d'apparaître, l'ombre restait granuleuse tant qu'il ne bougeait pas. Elle est propre tout de suite.
- **Luminosité de l'image** : la carte pouvait la mesurer pendant qu'elle effaçait encore la mesure d'avant. Chaque étape attend la précédente.
- **Photos du téléphone** : elles attendent la fin du flash blanc.
- **Comptes à rebours du jeu** : ils prenaient du retard, d'autant plus que les images sont courtes. Ils suivent l'horloge du jeu.
- **Lumière indirecte** : baissée après « Ultra », elle gardait la grille fine d'« Ultra », et son travail pour la carte, jusqu'au redémarrage.

### Plantages et sauvegardes

- **Carte qui se fige et jeu qui se ferme** (erreur `0x887A0006`), surtout avec des explosions ou du feu. Quand le jeu envoie un lot de calculs, LarpMoreBetter ne passait à la carte que les constantes des pages déjà rendues, pas celles des pages que le lot lit encore. Les particules pouvaient alors lire un ancien compte et tourner des secondes, jusqu'à ce que Windows relance la carte. Ces pages partent maintenant avec le lot, comme celles du dessin. Le défaut est aussi dans la 1.0.0, où la limite de tours le cachait le plus souvent. La cause et la correction viennent de Suspect.
- En plus, deux comptes des particules sont bornés à 64 dans 19 calculs : les couches d'une particule (le jeu n'a que 12 cases pour elles) et les groupes d'émetteurs (8 au plus dans le jeu). Aucun vrai compte ne change.
- **Calcul qui tourne sans fin** : deux calculs qui rendent des places de mémoire s'arrêtaient à zéro tout rond, en comptant à l'envers. Quand le compte était déjà sous zéro, la carte se figeait. Ils s'arrêtent maintenant à zéro ou en dessous.
- Trente-cinq protections à des endroits où le jeu s'arrête tout seul, lit une donnée qui n'est plus là ou reste bloqué : scripts de mission, carrefours, roues, pièces d'objets, menus, changement des réglages graphiques, sauvegardes, chargements sur un disque lent, listes pleines… La plupart ne font rien tant que tout va bien. Chacune se coupe à part, et `LARP_GUARDS = "0"` les coupe toutes.
- Une sauvegarde retenue un instant par un autre programme (antivirus, synchronisation) est retentée pendant 5 secondes.
- Fermer la fenêtre pendant une sauvegarde la laisse finir, 4 secondes au plus.

### Objets

- **Plus rien n'est laissé de côté pendant qu'un shader se compile.** LarpMoreBetter 0.9.1 ne dessinait pas les objets dont le shader n'était pas prêt, pendant 3 secondes au plus. Ici, le dessin attend. Le journal compte à part ce qu'un réglage coupe (flou de profondeur, vagues de chaleur) et ce qui manque vraiment, qui doit rester à 0.
- Les **vagues de chaleur** ont leur propre réglage (`LARP_HEATWAVE`). Elles ne passent plus par `LARP_SKIP_PIPELINES`, qui est vide d'office et ne sert qu'aux essais.
- Les **shaders réécrits à la main sont coupés d'office** : ceux du jeu tournent, traduits tels quels. Pour les remettre : page Lancement, « Remplacement de shaders » sur Auto.

### Ray tracing

- Une structure prend toutes ses géométries, jusqu'à la limite de DirectX 12 (16 777 216). Avant, celles au-delà de 65 536 n'étaient pas construites.
- Un appel du jeu construit toutes les structures qu'il demande. Avant, celles au-delà de 4 096 étaient oubliées.
- Quand une vue demande le plan de la scène avant qu'il soit construit, elle reçoit ce plan-là, à sa vraie adresse, et le voit dès qu'il est fait. Avant, elle recevait un plan vide à la place.
- Un rayon traverse toutes les surfaces qu'il trouve. Avant, il s'arrêtait après 4 095.
- Sur AMD et Intel, la protection de LarpMoreBetter reste : le calcul est sauté tant que son plan n'est pas construit.

### Boucles des shaders

- **Plus aucune limite de tours.** Avant, une boucle s'arrêtait à 128, 256 ou 4 096 tours selon le type de shader. Ici, elle finit quand le jeu le dit. Seuls trois comptes ont une borne, au-dessus de tout ce que le jeu demande : deux pour les particules (voir « Plantages ») et un pour un reflet d'objectif (plus bas). `LARP_SHADER_LOOP_LIMIT` ne marche plus que dans les versions de diagnostic.
- La limite cachait un défaut : sur PC, un groupe de pixels ou de calculs qui n'a plus rien à faire pouvait tourner sans fin dans une boucle que la console lui fait sauter. Il en sort maintenant tout seul, ou n'y entre pas. La méthode vient de [qfv](https://github.com/lewisdoesstuff/qfv), adaptée.
- Une boucle sur « nombre moins un » ne fait aucun tour quand ce nombre est 0. Le jeu en a toujours au moins un : 0 veut dire que la donnée n'est pas encore arrivée, et la carte tournerait sans fin (33 shaders, surtout les cheveux).
- Tous les shaders de mon installation (18 921) ont été traduits puis simulés avec des données vides. Il en restait 27 qui tournaient sans fin quand leur donnée manque, comme ils le feraient sur la console. Plus aucun depuis la 1.1.0 :
  - Le calcul du feu et 23 shaders de végétation suivent une liste, où chaque élément dit où est le suivant. Vide, le premier élément se désigne lui-même et la liste tourne en rond. Elle s'arrête maintenant quand un élément se suit lui-même. Une vraie liste n'en a jamais, et ce n'est pas une limite de tours : une liste peut être aussi longue que le jeu veut.
  - Un reflet d'objectif cherche à quelle étoile appartient un point, étoile après étoile. La recherche s'arrête à la 2 048ᵉ : les constantes du jeu ont la place d'en décrire moins que ça.
  - Les deux calculs qui rangent la mémoire des effets : voir « Calcul qui tourne sans fin », plus haut.
  - Trois autres dépassent la patience du simulateur sans tourner sans fin : deux comptent longtemps puis s'arrêtent, et un attend un autre fil de calcul, ce qu'un simulateur d'un seul fil ne peut pas jouer.

### Travail de la carte graphique

- **Objets dessinés** : sur une carte qui travaille par 32, un groupe de 128 fils coûte presque deux fois plus que 32 fils qui passent quatre fois. LarpMoreBetter regroupait déjà ainsi 1 164 des 1 389 programmes d'objets relevés ici. 207 autres le sont maintenant, ceux qui dessinent plusieurs pièces à la fois, dont les plus courants : 25 à 31 % de temps en moins hors du jeu, sur quatre mesurés.
- **Ce qui est le même pour tout un groupe n'est fait qu'une fois** au lieu de quatre, dans presque tous ces programmes : 6 % de temps en moins en moyenne sur 78 mesurés hors du jeu, 23 % pour le meilleur, 8 % de plus pour le pire.
- Ces deux changements ont été comparés sur la carte, programme par programme, avec des données au hasard : aucune position ne change. Sur 1 389 programmes, 1 216 donnent exactement la même chose, et 160 une couleur ou une autre valeur qui diffère au dernier chiffre. Treize, dont le nombre de tours dépend des données, n'ont pas pu être comparés ainsi.
- **Voitures rechargées sans arrêt** : un script du jeu redemande un endroit toutes les 0,4 seconde. Treize à dix-huit voitures y étaient lues puis jetées à chaque fois, 45 à 60 Mo. Elles restent en place.
- Ce que le jeu relit à chaque image (hauteur de l'eau, cartes de la foule) passe par la file de copie. La carte ne s'arrête plus de dessiner pour l'envoyer : 19 et 46 millionièmes de seconde au lieu de 83 et 235 hors du jeu, pour 1 et 2,75 Mo.
- **Vingt et un calculs du jeu de plus réécrits à la main.** Ils ne servent que si « Remplacement de shaders » est sur Auto, comme les cinq de la 1.0.0. Temps en moins hors du jeu, à résultat égal (aux derniers chiffres près pour les nuages, la grille de luminance et la mer) :
  - cinq des nuages, environ 13 % (Tequila, par Shiraz) ;
  - la grille de luminance, environ 50 %, les pixels découverts, 39 %, et les lumières par tuiles, 60 à 68 % (Bedrock) ;
  - deux rangements des rayons, 72 à 88 % (Tequila, par Bedrock) ;
  - les cases de brouillard, 37 à 93 %, et de lumières, 2 à 42 %, les lumières d'un carreau, 17 à 89 %, le flou proche, 29 %, et le maximum d'un bloc, 23 à 29 % (Tequila) ;
  - un tri par fusion, 20 à 49 %, trois choix des morceaux d'objets à dessiner, 26 à 45 %, et les deux passes des vagues de la mer, 39 à 54 % (écrits ici).
- Traducteur de shaders : une barrière placée avant le premier accès à une vue n'attend plus la mémoire de toute la carte.

### Launcher

- **Cinq langues** : français, anglais, portugais du Brésil, arabe et chinois simplifié. Au premier lancement, il prend celle de Windows, ou l'anglais si Windows est dans une autre langue. On en change avec le bouton au globe, sur l'accueil et pendant la préparation du jeu. Le choix est gardé dans `%LOCALAPPDATA%\LarpLauncher\language.txt`, et reste après une mise à jour. En arabe, toute la fenêtre se lit de droite à gauche. Les lettres arabes et chinoises viennent des polices de Windows. Les menus du jeu (F10) ne changent pas.
- **Discord** : un bouton sur l'accueil et pendant la préparation ouvre notre serveur dans le navigateur.
- **Préparer les shaders**, dans Outils > Cache de shaders : le launcher les fabrique avant de jouer, sans lancer le jeu. À refaire après un nouveau pilote ou si le dossier change de place. On peut l'arrêter et reprendre plus tard. Il faut avoir joué une fois : c'est le jeu qui écrit la liste.
- **Cache de shaders** : il porte maintenant l'empreinte du traducteur. Quand une version change les shaders, le launcher le dit, ouvre un cache neuf et propose d'effacer l'ancien dans Outils > Cache de shaders. Avant, il annonçait qu'il n'y avait rien à recompiler, et les vieux shaders restaient pour toujours sur le disque. Le cache neuf reprend les listes que le jeu a déjà écrites (LarpMoreBetter n'en reprend que deux).
- Choisir LOW SPEC avec F10, en jeu, change aussi tout de suite la foule et le trafic.
- Les journaux et les rapports de plantage ne contiennent plus le nom du compte Windows, le nom du PC ni le chemin des dossiers.

### Crédits

- Les projets d'avant larp-frontier sont nommés : VIctory, XCL et larp / CNF.
- Ce qui vient d'autres projets dans cette version est dans [CREDITS.md](CREDITS.md).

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
| `LARP_BACKS_ASIDE = "0"` | relectures par la file de copie |
| `LARP_FAR_CORNERS = "0"` | coins de la zone détaillée en double précision |
| `LARP_LONG_RAYS = "0"` | rayons de lumière tirés à nouveau à chaque image |
| `LARP_OWN_PLACE = "0"` | lumière autour des étagères |
| `LARP_LONG_NOISE = "0"` | motif de points sur 64 images |
| `LARP_TREE_FADE = "0"`, `LARP_TREE_FAR_FADE = "0"` | passage plus doux des arbres, de près et au loin |
| `LARP_WATER_STEP = "0"` | vagues à la vraie vitesse |
| `LARP_LAMP_MAPS = "0"` | une place par lampe pour ses ombres |
| `LARP_WATER_GLASS = "0"` | vitres dessinées après l'eau |
| `LARP_FIRST_MOVE = "0"` | ombres des objets qui viennent d'apparaître |
| `LARP_EXPOSURE_WAIT = "0"` | luminosité mesurée étape par étape |
| `LARP_PHOTO_FLASH = "0"` | photos du téléphone après le flash |
| `LARP_FRAME_MILLISECONDS = "0"` | comptes à rebours à l'heure |
| `LARP_PROBE_GRID = "0"` | grille de lumière du réglage choisi |
| `LARP_STEADY_PLACES = "0"` | endroits gardés entre deux demandes d'un script |
| `LARP_OPT_ACTIVE = "MESH-FOLD-SEVERAL=0,MESH-FOLD-COMMON=0"` | objets regroupés par 32, et ce qui n'est fait qu'une fois (tous les shaders sont alors à refaire) |
| `LARP_GUARDS = "0"` | protections contre les plantages |
| `LARP_COMPUTE_PAGES = "0"` | constantes envoyées avec les lots de calcul |
| `LARP_SAVE_LET_END = "0"` | attente de la sauvegarde à la fermeture |
| `LARP_REWRITTEN_SHADERS = "0"` | calculs réécrits (déjà coupés d'office depuis la 1.1.0) |
| `LARP_DSTORAGE_BARRIER_PRIO = "0"` | ordre de lecture des textures |
| `LARP_STALL_WATCH = "0"` | témoin de blocage |
| `LARP_MINUTE_REPORT = "0"` | bilan chaque minute |
