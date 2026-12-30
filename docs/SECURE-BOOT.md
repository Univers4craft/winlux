# Secure Boot

## Published ISOs: turn Secure Boot off for now

The ISOs published today are built without the signed chain below (#1216):
their GRUB and the Winlux kernel are not signed. A PC with Secure Boot on
refuses them right away, before Winlux can show anything (on QEMU/OVMF:
`Access Denied`, then "No bootable option or device was found").

To start Winlux on such a PC:

1. Restart and open the firmware menu (often F2, F10, F12, Del or Esc
   while the maker's logo shows; on a PC that already runs another system,
   its advanced restart options can open it too).
2. Find **Secure Boot** (often under *Boot*, *Security* or
   *Authentication*) and set it to **Disabled**. Some PCs first ask you to
   set a supervisor password.
3. Save and restart from the Winlux USB stick or DVD.

An installed Winlux keeps working when Secure Boot stays off. Disk
encryption (LUKS) does not depend on Secure Boot.

The rest of this page describes the signed chain that the recipe can
already build (`WINLUX_SECUREBOOT=1`), for the day release ISOs use it.

## Chaîne signée (construction)

Winlux démarre avec Secure Boot activé grâce à la chaîne de confiance standard
des distributions Linux :

```
micrologiciel UEFI → shim signé (BOOTX64.EFI) → GRUB signé (grubx64.efi) → noyau signé
                         └─ MokManager (mmx64.efi) : enregistrement de clés locales
```

Tout se fait localement : aucun compte, aucune connexion réseau, aucune donnée
envoyée. Le shim et le GRUB signés viennent des paquets Ubuntu `shim-signed` et
`grub-efi-amd64-signed`. Le shim est contresigné par l'autorité UEFI tierce
présente dans les micrologiciels des PC du commerce : c'est la seule façon
qu'un PC accepte de démarrer un système avec Secure Boot sans réglage manuel.
Pour s'en passer complètement, voir « Clés entièrement personnelles » plus bas.

## Construire une ISO compatible Secure Boot

```sh
sudo apt install shim-signed grub-efi-amd64-signed grub-pc-bin mtools dosfstools xorriso
WINLUX_SECUREBOOT=1 WINLUX_KERNEL=/boot/vmlinuz-<version> WINLUX_KERNEL_RELEASE=<version> \
    scripts/build-live-iso.sh
```

- L'ISO reste hybride : BIOS (El Torito), UEFI et clé USB (`dd`).
- Le noyau doit être signé. Un noyau Ubuntu (`linux-image-*`) l'est déjà ; un
  noyau compilé soi-même doit être signé avec une clé MOK (ci-dessous).
- Sans `WINLUX_SECUREBOOT=1`, la construction reste identique à avant
  (`grub-mkrescue`, GRUB non signé : il faut désactiver Secure Boot).

## PC à micrologiciel UEFI 32 bits (tablettes Atom)

Certaines tablettes et petits PC (Intel Atom Bay Trail / Cherry Trail) ont un
processeur 64 bits mais un micrologiciel UEFI 32 bits. Winlux reste 64 bits ;
seul le premier chargeur existe aussi en 32 bits, `EFI/BOOT/BOOTIA32.EFI`, à
côté de `BOOTX64.EFI` (paquet `grub-efi-ia32-bin`). L'ISO, la clé USB, le
disque installé, la clé de secours et la réinitialisation portent les deux, et
le micrologiciel prend seul celui de son mode. Sur une partition EFI partagée
avec Windows, l'installateur pose uniquement le chargeur du mode détecté
(`/sys/firmware/efi/fw_platform_size`). Le noyau Ubuntu démarre dans ce mode
mixte (`CONFIG_EFI_MIXED`). En UEFI 32 bits, le menu GRUB reste en texte : son
terminal graphique fait planter le noyau 64 bits juste après le chargement
(reproduit sous QEMU avec OVMF 32 bits et le noyau 7.0 d'Ubuntu 26.04).
En UEFI 32 bits, chaque entrée du menu ajoute `no5lvl` (paramètre documenté du
noyau : pagination à 4 niveaux) : en mode mixte, le noyau 7.0 plante dans les
services d'exécution UEFI quand la pagination à 5 niveaux (LA57) est active
(reproduit sous QEMU avec `-cpu max`, OVMF 32 bits). Les Atom n'ont pas LA57,
et le manque de pages de 1 Go n'y est pour rien : avec
`-cpu max,pdpe1gb=off,la57=off` sans option, ou `-cpu max` avec `no5lvl`, le
noyau lit et écrit les variables UEFI (#2747). Jusqu'à la v0.2.21, ces entrées
ajoutaient `efi=noruntime`, qui coupait les variables UEFI : l'installateur ne
pouvait pas créer l'entrée de démarrage « Winlux », et un micrologiciel qui ne
tente pas `EFI/BOOT/BOOTIA32.EFI` sur le disque interne (tablette Acer à
micrologiciel Insyde : « No Bootable Device », menu F12 vide) ne démarrait pas
le système installé. La spécification UEFI (2.10, section 3.1.2) prévoit bien
cette recherche par défaut sur les supports fixes comme amovibles, mais tous
les micrologiciels ne la font pas : l'entrée de démarrage reste nécessaire.
Autre limite du mode mixte : le noyau 7.0 passe au micrologiciel des adresses
tronquées à 32 bits. Dès qu'une partie de la mémoire se trouve au-delà de
4 Gio, les variables UEFI échouent (`efivars: get_next_variable:
status=8000000000000002`, efivarfs vide) et l'entrée ne peut pas être créée
(reproduit sous QEMU : 2 Go ou 3 Go sous 4 Gio fonctionnent, 3 Go en q35 non).
Les menus UEFI 32 bits de la clé ajoutent donc `mem=4G` : la session live
perd la mémoire placée au-delà de 4 Gio, le système installé la garde
(Forgejo #90).
Même cause, plus grave : avec de la mémoire au-delà de 4 Gio, le chargeur peut
placer le noyau au hasard au-dessus de cette limite (KASLR) ; le retour du
micrologiciel 32 bits saute alors à une adresse tronquée et le noyau panique
dès 0,8 s (« kernel tried to execute NX-protected page », Forgejo #673 : 2
démarrages sur 2 sous QEMU/TCG avec 4 Go). `mem=4G` l'évite sur la clé (5 sur
5) ; le système installé démarre en `nokaslr` (5 sur 5), qui garde toute la
mémoire.
Sur une partition partagée avec Windows, l'installateur pose
`EFI/winlux/grubia32.efi` et son entrée de démarrage.

Il n'existe pas de shim signé en 32 bits : sur ces machines, **désactivez
Secure Boot** dans le menu du micrologiciel. La chaîne signée 64 bits n'est
pas touchée. La validation de `release.yml` démarre l'ISO et le disque
installé sous QEMU avec OVMF 32 bits (`scripts/fetch-ovmf-ia32.sh` : Ubuntu 26.04
n'a plus le paquet `ovmf-ia32`, celui de 24.04 est vérifié par SHA-256), et
`scripts/check-iso-boot-paths.sh` fait échouer la construction si l'un des
trois chemins (BIOS, UEFI 64 bits, UEFI 32 bits) manque.

L'installateur (graphique ou `scripts/install.sh`) copie la même chaîne sur
l'ESP du disque cible quand `/usr/lib/shim/shimx64.efi.signed` est présent.
Le mode récupération (« Réparer le démarrage ») la réinstalle aussi.

## Vérifier

```sh
winlux-secureboot status   # état du micrologiciel et clés MOK enregistrées
winlux-secureboot check    # shim, MokManager et GRUB signés présents
sh scripts/test-secureboot-qemu.sh                     # QEMU + OVMF, Secure Boot imposé
WINLUX_TEST_BIOS=1 sh scripts/test-secureboot-qemu.sh  # même image en BIOS
```

Le test construit une petite ISO avec le vrai `grub.cfg` du live et vérifie,
depuis le noyau démarré, que la variable `SecureBoot` vaut 1.

## Signer un noyau ou un module avec une clé locale (MOK)

```sh
sudo winlux-secureboot gen-mok              # /var/lib/winlux/secureboot/MOK.{key,crt,der}
sudo winlux-secureboot sign-kernel /boot/vmlinuz
sudo winlux-secureboot enroll               # choisir un mot de passe temporaire
sudo reboot
```

Au redémarrage, l'écran bleu **MokManager** apparaît : *Enroll MOK* →
*Continue* → *Yes* → mot de passe → *Reboot*. La clé est alors acceptée par le
shim. Pour un module noyau :

```sh
/usr/src/linux-headers-$(uname -r)/scripts/sign-file sha256 \
    /var/lib/winlux/secureboot/MOK.key /var/lib/winlux/secureboot/MOK.der module.ko
```

`MOK.key` est la clé privée : elle reste sur la machine (droits 600), elle ne
doit pas être publiée ni ajoutée au dépôt.

## Clés entièrement personnelles

Pour ne dépendre d'aucune autorité extérieure, on peut remplacer les clés du
micrologiciel : mettre le PC en *Setup Mode* dans le menu UEFI, enregistrer sa
propre clé de plateforme (PK), KEK et base `db`, puis signer directement GRUB
et le noyau avec `sbsign`. C'est plus robuste vis-à-vis des tiers mais propre
à chaque machine (une mise à jour du micrologiciel peut réinitialiser les
clés), donc non automatisé ici.

## Limites connues

- Le GRUB signé n'accepte que ses modules intégrés : `grub.cfg` n'utilise que
  `search`, `linux`, `initrd`, `configfile`, `echo`, `sleep`, `serial`.
- Sous Secure Boot, le noyau active le *lockdown* : les modules non signés sont
  refusés. Les pilotes Ubuntu sont signés ; un pilote externe (NVIDIA DKMS…)
  doit être signé avec la clé MOK.
