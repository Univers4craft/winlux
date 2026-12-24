# #3484 : deux cartes son PCI s'appellent toutes deux « Audio interne » chez
# WirePlumber ; Paramètres > Son et le volet du volume les distinguent par le
# nom de leur carte (puis par un numéro).
import ast as _ast_3484
def _fonctions_3484(fichier):
    arbre = _ast_3484.parse((SCRIPTS / fichier).read_text(encoding="utf-8"))
    code = [n for n in arbre.body if isinstance(n, _ast_3484.FunctionDef) and n.name in ("device_label", "distinct_labels")]
    espace = {}
    exec(compile(_ast_3484.Module(body=code, type_ignores=[]), fichier, "exec"), espace)
    return espace["distinct_labels"]
_cartes_3484 = [
    {"name": "a", "description": "Audio interne Stéréo analogique", "properties": {"alsa.card_name": "HDA Intel PCH"}},
    {"name": "b", "description": "Audio interne Stéréo analogique", "properties": {"alsa.card_name": "Intel 82801AA-ICH"}},
    {"name": "c", "description": "Casque USB", "properties": {"alsa.card_name": "USB Audio"}},
    {"name": "d", "description": "Audio interne Stéréo analogique", "properties": {"alsa.card_name": "HDA Intel PCH"}},
]
_vus_3484 = {f: _fonctions_3484(f)(_cartes_3484) for f in ("winlux-settings-pages.py", "winlux-popup.py")}
print(f"      {_vus_3484['winlux-settings-pages.py']}")
ok(all(len(set(v)) == 4 and v[2] == "Casque USB" and "HDA Intel PCH" in v[0] and "82801AA" in v[1]
       for v in _vus_3484.values()),
   "Son : deux cartes « Audio interne » distinguées par le nom de leur carte, puis un numéro (#3484)")
