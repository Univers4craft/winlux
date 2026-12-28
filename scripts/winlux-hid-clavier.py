#!/usr/bin/python3 -IS
"""Aide udev (#1385) : un nœud hidraw est-il l'interface clavier d'un appareil ?

Lit le descripteur de rapports HID (/sys/…/report_descriptor) et cherche une
collection « application » de premier niveau Generic Desktop / Keyboard (6)
ou Keypad (7). Imprime WINLUX_HID_KEYBOARD=1 ou 0 pour IMPORT{program}.
Descripteur illisible : 1 (dans le doute, le nœud reste à root).
"""
import sys


def is_keyboard(desc):
    """Vrai pour une collection Keyboard/Keypad à n'importe quelle profondeur,
    ou un élément Input de la page Keyboard/Keypad (0x07) : un récepteur peut
    porter les touches dans une collection d'une autre page. Pile Push/Pop
    suivie ; descripteur tronqué ou bizarre : clavier (dans le doute)."""
    page = 0
    stack = []
    usages = []
    i = 0
    while i < len(desc):
        prefix = desc[i]
        if prefix == 0xFE:                      # élément long : ignoré
            if i + 2 >= len(desc):
                return True
            i += 3 + desc[i + 1]
            continue
        size = (0, 1, 2, 4)[prefix & 3]
        if i + 1 + size > len(desc):
            return True                         # tronqué : dans le doute, clavier
        value = int.from_bytes(desc[i + 1:i + 1 + size], "little")
        kind = (prefix >> 2) & 3
        tag = prefix >> 4
        i += 1 + size
        if kind == 1 and tag == 0:              # Usage Page (global)
            page = value
        elif kind == 1 and tag == 0xA:          # Push
            stack.append(page)
            if len(stack) > 64:
                return True
        elif kind == 1 and tag == 0xB:          # Pop
            if not stack:
                return True
            page = stack.pop()
        elif kind == 2 and tag in (0, 1, 2):    # Usage, Usage Minimum, Usage Maximum
            usage = value if size == 4 else (page << 16) | value
            usages.append(usage)
            if usage >> 16 == 0x07:
                return True
        elif kind == 0 and tag == 0xA:          # Collection
            if any(u in (0x0001_0006, 0x0001_0007) for u in usages[:1]):
                return True
            usages = []
        elif kind == 0 and tag == 0x8:          # Input
            if page == 0x07:
                return True
            usages = []
        elif kind == 0:                         # Output, Feature, End Collection
            usages = []
    return False


def main(argv):
    try:
        with open(argv[1], "rb") as handle:
            desc = handle.read(65536)
    except (OSError, IndexError):
        print("WINLUX_HID_KEYBOARD=1")
        return 0
    print("WINLUX_HID_KEYBOARD=" + ("1" if is_keyboard(desc) else "0"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
