#!/usr/bin/env python3
"""Regenerate corpus.json: every case in CASES is run through the real Vim (`vim -es`) and the
resulting text, cursor and unnamed register are recorded. The Rust test
`vim::tests::corpus::the_engine_matches_recorded_vim_behaviour` replays the same keys through
the engine and compares. Run `python3 gen.py` after editing CASES (needs `vim` >= 9 on PATH).

Keys use Vim notation: <Esc> <CR> <BS> <C-r> <C-v> <Left> <Right> <Up> <Down> <lt>.
Each case: (name, text, keys[, start]) with start = (line, byte column), both 1-based, default (1, 1).
"""
import json, os, re, subprocess, sys, tempfile

CASES = []

def case(name, text, keys, start=(1, 1)):
    CASES.append((name, text, keys, start))

def many(prefix, text, items, start=(1, 1)):
    for keys in items:
        case(f"{prefix} {keys}", text, keys, start)

W = "alpha beta.gamma  delta\nsecond line here\n\nlast para one\nlast para two\n"
# --- motions -------------------------------------------------------------------------------
many("word motions", W, ["w", "2w", "3w", "W", "2W", "e", "2e", "E", "b", "B", "ge", "gE", "0", "$", "^", "wwwb", "wwwwwwww", "wwwwwwwwwwwwwwwwwwwww"])
many("word motions from the middle", W, ["w", "b", "e", "ge", "B", "E"], start=(1, 9))
many("word motions on line 2", W, ["w", "b", "e", "ge", "2w", "$", "^"], start=(2, 4))
many("lines", W, ["j", "3j", "10j", "k", "G", "gg", "2G", "4G", "jjj", "Gk", "+", "-", "_", "2_", "jj0", "j$j", "$jj", "j$kk"])
many("find", "a-b-c-d-e\nxx-yy-zz\n", ["f-", "2f-", "3f-", "9f-", "F-", "t-", "2t-", "$F-", "$T-", "f-;", "f-;;", "f-,", "t-;", "t-;;", "$F-;", "$F-,", "fx", "tx"])
many("percent", "if (a[1] && {b}) { c(d) }\nnext\n", ["%", "f[%", "f{%", "$%", "f)%", "ff%"])
many("paragraphs", "a\nb\n\nc\nd\n\n\ne\n", ["}", "2}", "}}", "}}}", "G{", "G{{", "j{", "jj}", "jjj}"])
many("screen and marks", "1\n2\n3\n4\n5\n6\n", ["H", "L", "M", "jmajj'a", "jjmakk`a", "jjmagg'a", "majjd'a"])
many("column", "abcdefghij\nxy\n", ["5|", "|", "20|", "$j", "3|j"])
# --- operators + motions -----------------------------------------------------------------
many("delete", W, ["dw", "d2w", "2dw", "3dw", "dW", "de", "dE", "db", "dB", "dge", "d0", "d$", "d^", "dj", "dk", "dG", "dgg", "d}", "dd", "2dd", "3dd", "dh", "dl", "dfa", "dta", "dFa", "dTa", "dt.", "d/gamma<CR>", "dwdw", "ddp", "dd.", "d3l", "D", "2D", "x", "3x", "X", "3X", "dl.", "dwu", "ddu"])
many("delete at last word of line", W, ["dw", "d2w", "dW", "cw<Esc>", "cwX<Esc>", "yw$p"], start=(1, 20))
many("delete from the middle", W, ["dw", "db", "de", "d0", "d^", "d$", "dge", "dtb", "dfb", "diw", "daw", "yiwP", "ciwZ<Esc>"], start=(1, 8))
many("delete on last line", "one\ntwo\nthree\n", ["dd", "dk", "dj", "ddp", "2dd", "ddP", "Gdd", "Gddp", "GddP", "Gdk", "dG", "jdG", "jdgg", "Gp", "GP"], start=(1, 1))
many("delete on last line from the end", "one\ntwo\nthree\n", ["dd", "2dd", "ddp", "dk", "dgg", "yyP", "yyp", "3dd", "d3j", "d2k"], start=(3, 1))
many("empty lines", "a\n\n\nb\n", ["dd", "jdd", "jddp", "dw", "jdw", "jx", "jw", "jb", "jD", "jyyp", "jjyyP", "jJ", "jjJ"])
many("change", W, ["cwX<Esc>", "cWX<Esc>", "c2wX<Esc>", "ceX<Esc>", "cbX<Esc>", "c$X<Esc>", "c0X<Esc>", "ccX<Esc>", "2ccX<Esc>", "CX<Esc>", "SX<Esc>", "sX<Esc>", "3sX<Esc>", "cjX<Esc>", "cG<Esc>", "cfaX<Esc>", "ctaX<Esc>", "cwX<Esc>.", "cwX<Esc>w.", "cwX<Esc>w2.", "cwX<Esc><U>wcwY<Esc>u", "cwa<CR>b<Esc>", "cc<Esc>"])
many("yank and put", W, ["yw$p", "yw$P", "yy$p", "yyP", "yyjp", "2yyp", "2yyjjP", "ywP", "y$P", "y$p", "yiwp", "yawp", "3yyGp", "yyp.", "yyp..", "yy3p", "yw3P", "Yp", "yeP", "ybP", "yGp", "ygg", "yggP", "xp", "xP", "ddP", "dwP", "dwp", "dwwP", "dbp", "d$p", "d$P", "yyjdd0P", "yyGP"])
many("registers", W, ['"ayyj"ayy"ap', '"ayw"bywj"ap"bp', '"Ayw', '"ayw"Aywj"ap', '"_ddp', 'yyj"_ddp', 'yyjdd"0p', 'yyjdd"1p', 'dwjdd"1p"2p', 'dwdwdw"-p', 'dd"1p', 'ddjdd"1p"2p"3p', '"add"Add"ap', 'yw"0p', 'yyp"0p'])
many("case and shift", W, ["g~w", "gUw", "guw", "gUU", "guu", "g~~", "gUiw", "g~$", "gUgU", "gugu", "g??", "g?w", "~", "3~", "20~", "gUj", "g~G", "gUap", ">>", "<<", ">j", "2>>", ">G", ">>.", ">ip", ">>>>", "w>>", ">>j<<", "3>>", "=="], start=(1, 1))
many("shifting back", "    a\n        b\n\tc\nd\n", ["<<", "j<<", "jj<<", "<j", "<G", "jj>>", "2<<", "G<<", ">>", "j>>"])
many("join", "a\n  b\nc  \nd\n)e\n\nf\n", ["J", "3J", "jJ", "jjJ", "jjjJ", "4J", "gJ", "3gJ", "jgJ", "GJ", "5J", "10J", "JJ", "J.", "jjjjjJ", "j2J"])
many("replace and misc", "hello world\nfoo\n", ["rx", "3rx", "20rx", "rxl.", "r<CR>", "$rx", "llrx", "ra.", "xu", "x<U>xu", "x<U>xuu", "x<U>xu<C-r>", "x<U>xuu<C-r><C-r>", "ddu<C-r>", "iab<Esc>u", "iab<Esc>uu", "x.", "x..", "3x.", "3x2."])
# --- text objects -----------------------------------------------------------------------
T = 'say "hello there" and (foo (bar) baz) [x] {y z} <a b>\nsecond "q" line\n'
many("objects", T, ["diw", "daw", "diW", "daW", 'di"', 'da"', "di(", "da(", "dib", "dab", "di[", "da[", "di{", "da}", "di<", "da>", "ciwX<Esc>", "yiwP", "viwd", "vawd", "2diw", "2daw", "3diw", "d2aw", 'ci"X<Esc>'], start=(1, 1))
many("objects in the middle", T, ["diw", "daw", 'di"', 'da"', "di(", "da(", "di)", "dib", "yi(P", "ci(X<Esc>", "vi(d", "va(d", "vi(i(d", "vi(a(d"], start=(1, 22))
many("objects on delimiters", T, ["di(", "da(", "di)", "dib"], start=(1, 17))
many("quote objects", 'a "b c" d "e f" g\n', ['di"', 'da"', 'ci"X<Esc>', '2di"', 'di"..'], start=(1, 4))
many("quote objects 2", 'a "b c" d "e f" g\n', ['di"', 'da"', 'ci"X<Esc>'], start=(1, 12))
many("quote objects 3", 'it\'s a "test"\n', ["di'", "da'", 'di"'], start=(1, 6))
# Tag blocks `it` / `at` (Vim's current_tagblock): every cursor position of each text, one operator
# set per text. Starts are 1-based (line, byte column) on character boundaries.
def tag_cases(name, text, ops, step=1):
    if not text.endswith("\n"):
        text += "\n"
    for lnum, line in enumerate(text.split("\n")[:-1] if text.endswith("\n") else text.split("\n"), 1):
        col = 1
        for i, ch in enumerate(line):
            if i % step == 0:
                for keys in ops:
                    case(f"{name} {keys} @{lnum}:{col}", text, keys, (lnum, col))
            col += len(ch.encode())
        if not line:
            for keys in ops[:1]:
                case(f"{name} {keys} @{lnum}:1", text, keys, (lnum, 1))
TAG_OPS = ["dit", "dat", "d2it", "d2at", "cit<lt>X<Esc>", "yitP", "vitd", "vatd", "vititd", "vatatd", "vitatd"]
tag_cases("tag objects flat", "<a>x</a>", TAG_OPS)
tag_cases("tag objects nested", "<div><p>hello</p> <b>world</b></div> tail", ["dit", "dat", "d2it", "d3it", "d2at", "vitd", "vititd", "vatatd"])
tag_cases("tag objects deep", "<a><b><c>x</c></b></a>", ["dit", "dat", "d2it", "d3it", "d2at", "d3at", "vitd", "vititd", "vitititd", "vatatd"])
tag_cases("tag objects multi-line", "<div>\n  <p>one</p>\n  <p>two</p>\n</div>\n", ["dit", "dat", "d2it", "cit<lt>X<Esc>", "yitP", "vitd", "vatd", "vititd"], step=2)
tag_cases("tag objects indented close", "<ul>\n    <li>a</li>\n    <li>b</li>\n    </ul>\n", ["dit", "dat", "cit<lt>X<Esc>", "vitd"], step=3)
tag_cases("tag objects unmatched", "<br>text<br/><p>x</p><img src=\"a.png\"/>", ["dit", "dat", "d2it", "vitd"], step=2)
tag_cases("tag objects case", "<A>x</a> <a>y</A>", ["dit", "dat", "d2it", "vitd"])
tag_cases("tag objects attributes", "<a href=\"x\">link</a> and <a title=\">\">q</a>", ["dit", "dat", "vitd", "d2it"], step=2)
tag_cases("tag objects empty", "<a></a><b>\n</b>\n", ["dit", "dat", "cit<lt>X<Esc>", "yitP", "vitd", "vatd"])
tag_cases("tag objects split start tag", "<div\n  class=\"x\">\n  body\n</div>\n", ["dit", "dat", "d2it", "vitd"], step=2)
tag_cases("tag objects malformed", "<p>a <b>b</p> c</b>", ["dit", "dat", "d2it", "vitd"])
tag_cases("tag objects unclosed", "<li>one<li>two</ul>", ["dit", "dat", "d2it", "vitd"])
tag_cases("tag objects stray angle", "a < b <c>d</c>", ["dit", "dat", "vitd"])
tag_cases("tag objects multibyte", "<div>\u00e9<b>\u00fc\u4e16</b></div>", ["dit", "dat", "d2it", "vitd"])
tag_cases("tag objects word chars", "<h1 id=x>T</h1><my-tag>u</my-tag><x:y>v</x:y>", ["dit", "dat", "vitd"], step=3)
tag_cases("tag objects after text", "pre <i>x</i>\n\n<p>\n</p>\n", ["dit", "dat", "cit<lt>X<Esc>", "dd"], step=2)
tag_cases("tag objects blank lines", "<div>\n\n  x\n\n</div>\n", ["dit", "dat", "vitd", "yitP"])
tag_cases("tag objects close on text line", "<div>\n  text</div>\n<p>\n  a\n  b</p>\n", ["dit", "dat", "cit<lt>X<Esc>", "vitd"], step=2)
# Seeded tag soup: random pieces, random cursor, a handful of tag-object commands.
import random
_rng = random.Random(20240102)
_PIECES = ["<a>", "</a>", "<b>", "</b>", "<a href=\"x\">", "<br/>", "<br>", "<i >", "</i>", "text", " ", " ", "\n", "\n  ", "<", ">", "\"", "'", "<div\n", "x>", "</a >", "<!-- c -->", "\u00e9", "<p class='k'>", "</p>", "</A>", "<a\n  b=\"c\">"]
_SOUP_OPS = ["dit", "dat", "d2it", "d2at", "cit", "yit", "vitd", "vatd", "vititd", "vatatd", "vitatd", "Vitd", "vlitd", "vjatd", "dit.", "d3it"]
for _n in range(420):
    _text = "".join(_rng.choice(_PIECES) for _ in range(_rng.randint(3, 14)))
    if not _text.endswith("\n"):
        _text += "\n"
    _lines = _text.split("\n")[:-1]
    _line = _rng.randrange(len(_lines))
    _chars = _lines[_line]
    _idx = _rng.randrange(len(_chars)) if _chars else 0
    _col = len(_chars[:_idx].encode()) + 1
    _keys = _rng.choice(_SOUP_OPS)
    if _keys == "cit":
        _keys = "citX<Esc>"
    case(f"tag soup {_n} {_keys}", _text, _keys, (_line + 1, _col))
many("paragraph objects", "a\nb\n\nc\nd\n\ne\n", ["dip", "dap", "yipP", "yapGp", "cipX<Esc>", "jdip", "jjdip", "jjdap", "jjjdap", "jjjjdap", "Gdap", "Gdip", "d2ap", "d2ip", "vipd", "vapd", "jjjvipd"], start=(1, 1))
BLOCK = "fn x() {\n    a;\n    {\n        b;\n    }\n}\n"
many("block objects", BLOCK, ["di{", "da{", "ci{X<Esc>", "yi{P", "dB", "diB", "daB", "vi{d", "va{d", "jdi{", "jjjdi{", "jjjjdi{", "jjjjjdi{", "jjjjjjdi{", "jjjdi}", "j$di{"], start=(1, 1))
# --- visual -------------------------------------------------------------------------------
many("visual char", W, ["vd", "vld", "vjd", "vjld", "v$d", "v$y$p", "vey$p", "vwd", "vwwd", "vbd", "vojd", "vjohd", "vlly", "vllyP", "vllyp", "vc<Esc>", "vlcX<Esc>", "vlcX<Esc>j.", "vlU", "vlu", "vl~", "vlr-", "vlJ", "vj>", "vj<", "vlld.", "vjd.", "vld.", "v2ld", "vlxp", "vGd", "vggd", "v}d", "vtad", "vfad", "viwd", "vawd", "vipd", "vlldw.", "vp", "yyjvp", "yiwjvp", "yiwjwvep", "ywjvp", "ywwvpP", "vlyjvlp", "vlyjVp", "vVd", "vvd", "vl<Esc>x", "vlolx", "vlv", "vly", "vlyi"])
many("visual on the last empty line", "a\n\n", ["vd", "vx", "vy", "vc<Esc>", "vU", "v>", "vkd", "vkkd", "v$d"], start=(2, 1))
many("visual on the last empty line 2", "a\nb\n\n", ["vd", "vkd", "vjd", "Vd"], start=(3, 1))
many("visual line", W, ["Vd", "Vjd", "Vjjd", "Vy", "VyP", "Vyp", "Vjy$p", "Vc<Esc>", "VcX<Esc>", "VjcX<Esc>", "V>", "V<", "Vj>", "Vj>.", "V3>", "VU", "Vu", "V~", "VJ", "VjJ", "VjjJ", "Vr-", "Vkd", "Vjkd", "Vo<Esc>x", "Vjod", "Vjojd", "Vjd.", "Vd.", "VGd", "Vggd", "Vip", "Vipd", "Vjp", "yyjVp", "yyjVjp", "yyVp", "ddjVp", "VjVd", "VjvD", "VX", "VjD", "VjY", "VjYP", "Vjyjp", "VS", "VjR", "Vjd:s/a/b/<CR>"])
BLK = "abcdef\nghijkl\nmnopqr\nstuvwx\n"
many("visual block", BLK, ["<C-v>jd", "<C-v>jld", "<C-v>jjlld", "<C-v>jly", "<C-v>jlyP", "<C-v>jlyp", "<C-v>jlyj$p", "<C-v>jc<Esc>", "<C-v>jcX<Esc>", "<C-v>jlcX<Esc>", "<C-v>jIX<Esc>", "<C-v>jjAX<Esc>", "<C-v>jlIXY<Esc>", "<C-v>jlAXY<Esc>", "<C-v>j$AX<Esc>", "<C-v>jjIX<Esc>", "<C-v>jr-", "<C-v>jlrx", "<C-v>jlU", "<C-v>jlu", "<C-v>jl~", "<C-v>jl>", "<C-v>jl<", "<C-v>jlJ", "<C-v>jlod", "<C-v>jlOd", "<C-v>jlOx", "<C-v>jlxj.", "<C-v>jlyjjp", "<C-v>jlo<Esc>x", "<C-v>jld.", "<C-v>jjlld.", "<C-v>jlo<Esc>d", "<C-v>jlD", "<C-v>jlC<Esc>", "<C-v>jlX", "<C-v>jlYP", "<C-v>j$d", "<C-v>j$y$p"], start=(1, 2))
many("visual block short lines", "abcdef\nab\nabcdef\n", ["<C-v>jjlllld", "$<C-v>jjd", "l<C-v>jjIX<Esc>", "lllll<C-v>jjIX<Esc>", "lllll<C-v>jjAX<Esc>", "llll<C-v>jjAX<Esc>", "llll<C-v>jjd"])
many("gv and visual marks", W, ["vl<Esc>gvd", "vl<Esc>jgvd", "vlj<Esc>gvd", "vl<Esc>$gvy$p", "vl<Esc>`<x", "vl<Esc>`>x", "vl<Esc>'>x", "vjl<Esc>gg'<x", "vjl<Esc>`>x"])
# --- insert -------------------------------------------------------------------------------
many("insert commands", "  one two\nthree\n", ["iX<Esc>", "aX<Esc>", "IX<Esc>", "AX<Esc>", "oX<Esc>", "OX<Esc>", "3iX<Esc>", "3aX<Esc>", "3IX<Esc>", "3AX<Esc>", "3oX<Esc>", "3OX<Esc>", "gIX<Esc>", "giX<Esc>", "aX<Esc>gix<Esc>", "iX<Esc>.", "iX<Esc>j.", "ia<CR>b<Esc>", "A<BS><BS>X<Esc>", "i<BS>X<Esc>", "jI<BS>X<Esc>", "jI<Left>X<Esc>", "iab<Left>X<Esc>", "iab<Right>X<Esc>", "A<Right>X<Esc>", "jA<Down>X<Esc>", "ja<Up>X<Esc>", "3ia<Esc>u", "oa<CR>b<Esc>u", "oa<Esc>.", "ox<Esc>j.", "AX<Esc>u", "AX<Esc>u<C-r>", "iX<Esc>uu<C-r>", "RXY<Esc>", "RXYZW<Esc>", "R<BS>X<Esc>", "RXY<BS><BS><BS>Z<Esc>", "jRX<CR>Y<Esc>", "3RX<Esc>", "RX<Esc>.", "RX<Esc>j.", "2oa<Esc>", "cwX<Esc>3.", "ia<Esc>2.", "A;<Esc>j.", "A;<Esc>jj.", "ox<Esc>jjj.", "x2.", "ia<Esc>..", "oa<Esc>3.", "A;<Esc>.", "3A;<Esc>j."])
many("autoindent", "    one\n  two\n", ["o<Esc>", "ox<Esc>", "Ox<Esc>", "jox<Esc>", "jOx<Esc>", "Ax<CR>y<Esc>", "A<CR><CR>y<Esc>", "ccx<Esc>", "jccx<Esc>", "Sx<Esc>", "jSx<Esc>", "A<CR><Esc>", "ox<CR>y<Esc>", "jox<CR>y<Esc>"])
many("tab", "a\nb\n", ["A<Tab>x<Esc>", "I<Tab>x<Esc>", "jA<Tab><Tab>x<Esc>", "Ab<Tab>x<Esc>", "Abcd<Tab>x<Esc>"])
many("insert ctrl", "abc def\nxyz\n", ["A<C-w>X<Esc>", "A<C-w><C-w>X<Esc>", "A<C-u>X<Esc>", "jI<C-w>X<Esc>", "ylA<C-r>0<Esc>", "yyA<C-r>0<Esc>", "A<C-t>x<Esc>", "A<C-d>x<Esc>", "ji<C-d>x<Esc>"])
# --- search -------------------------------------------------------------------------------
S = "foo bar foo\nbaz foo bar\nFoo qux\nbar\n"
many("search", S, ["/foo<CR>", "/foo<CR>n", "/foo<CR>nn", "/foo<CR>nnn", "/foo<CR>nnnn", "/foo<CR>N", "/foo<CR>NN", "?foo<CR>", "?foo<CR>n", "?foo<CR>N", "G?foo<CR>", "/bar<CR>x", "/bar<CR>nx", "d/bar<CR>", "d/baz<CR>", "d?bar<CR>", "Gd?baz<CR>", "c/bar<CR>X<Esc>", "y/bar<CR>P", "/qux<CR>", "/qux<CR>dd", "/nomatch<CR>", "/nomatch<CR>x", "/\\<foo\\>/<CR>", "/ba.<CR>", "/ba.<CR>n", "/\\(foo\\|baz\\)<CR>", "/\\(foo\\|baz\\)<CR>nn", "/f\\+<CR>", "/o\\{2}<CR>", "/^b<CR>", "/r$<CR>", "/r$<CR>n", "/foo<CR>:noh<CR>n", "*", "#", "w*", "w#", "*n", "*N", "2*", "#n", "$#", "w*dw", "/foo<CR>/<CR>", "/foo<CR>?<CR>", "/foo<CR>//<CR>", "/bar<CR>/foo<CR>n", "/foo<CR>x.", "/foo<CR>cwX<Esc>n.", "/foo<CR>cwX<Esc>n.n."])
many("search ignorecase", S, [":set ic<CR>/foo<CR>nn", ":set ic<CR>/Foo<CR>n", ":set ic scs<CR>/foo<CR>nn", ":set ic scs<CR>/Foo<CR>", ":set ic scs<CR>/Foo<CR>n", ":set noic<CR>/FOO<CR>", ":set ic<CR>*", ":set ic<CR>*n"])
many("search wrap", S, [":set nows<CR>/foo<CR>nnn", ":set nows<CR>G?foo<CR>", ":set nows<CR>Gn", ":set nows<CR>/foo<CR>nnnn", ":set nows<CR>/bar<CR>nnn"])
# --- ex -----------------------------------------------------------------------------------
E = "one two\ntwo three\nthree four\nfour five\nfive six\n"
many("substitute", E, [":s/o/0/<CR>", ":s/o/0/g<CR>", ":%s/o/0/<CR>", ":%s/o/0/g<CR>", ":%s/t\\(.\\)/\\1T/<CR>", ":%s/\\(\\w\\+\\) \\(\\w\\+\\)/\\2 \\1/<CR>", ":2,3s/e/E/g<CR>", ":2s/e/E/g<CR>", ":.,+1s/e/E/<CR>", ":$s/f/F/<CR>", ":%s/e$/E/<CR>", ":%s/^/> /<CR>", ":%s/$/;/<CR>", ":%s/ /\\r/<CR>", ":%s/two/&&/<CR>", ":%s/x/y/<CR>", ":%s/x/y/e<CR>", ":%s#e#/#<CR>", ":s/o/0/g|s/t/T/<CR>", ":%s/TWO/2/i<CR>", ":%s/\\<t/T/g<CR>", ":%s/o\\|e/_/g<CR>", ":%s/[aeiou]//g<CR>", ":%s/\\d//<CR>", ":%s/e\\+/E/g<CR>", ":%s/\\s\\+/ /g<CR>", ":%s/\\(.\\)\\(.\\)/\\2\\1/<CR>", ":s/one/1/<CR>u", ":%s/o/0/g<CR>u", ":%s/o/0/g<CR>u<C-r>", "jVj:s/e/E/<CR>", "jvj:s/e/E/<CR>", ":s/t/T/<CR>j&", ":s/t/T/g<CR>j:&&<CR>", ":%s/o/0/<CR>:%s//1/<CR>", "/e<CR>:%s//E/g<CR>", ":%s/.*/\\U&/<CR>", ":%s/n/N/gn<CR>"])
many("ex ranges and commands", E, [":3<CR>", ":$<CR>", ":1<CR>", ":+2<CR>", ":2,3d<CR>", ":2d<CR>", ":%d<CR>", ":.,$d<CR>", ":2,3y<CR>P", ":2y<CR>Gp", ":2,3>", ":2,3>><CR>", ":2,3<<CR>", ":1,2j<CR>", ":j<CR>", ":2,4j!<CR>", ":2m0<CR>", ":2m$<CR>", ":1m2<CR>", ":1,2m4<CR>", ":2t0<CR>", ":2t.<CR>", ":1,2t$<CR>", ":3co1<CR>", ":2,3m0<CR>", ":$m0<CR>", ":0put<CR>", "yy:3put<CR>", "yy:$put<CR>", "yy:0put<CR>", "yy:2put!<CR>", "yyj:put<CR>", ":1,3d a<CR>\"ap", ":2ka<CR>:'ad<CR>", "jma:1<CR>:'a,$d<CR>", "jmajjmb:'a,'bd<CR>", ":/three/d<CR>", ":/three/,/five/d<CR>", ":2,/five/d<CR>", ":g/o/d<CR>", ":g/o/s/e/E/<CR>", ":v/o/d<CR>", ":g!/o/d<CR>", ":g/^/m0<CR>", ":g/o/normal Ax<CR>", ":%normal Ax<CR>", ":2,3normal Ax<CR>", ":%normal 0x<CR>", ":%normal dw<CR>", ":%normal jdd<CR>", ":sort<CR>", ":sort!<CR>", ":2,4sort<CR>", ":sort u<CR>", ":%sort i<CR>", ":%d<CR>u", ":g/o/d<CR>u", ":2,3d<CR>u<C-r>", ":2,3d<CR>u:2,3d<CR>", ":%j<CR>", ":%j!<CR>", ":2,3d x<CR>:put x<CR>", ":2d|3d<CR>", ":1d|1d|1d<CR>", ":5<CR>:d<CR>", ":$d<CR>", ":$d<CR>:$d<CR>", ":%y<CR>Gp", ":%y<CR>P", ":2,3>|4<CR>", ":2>3<CR>"])
many("ex bad input", E, [":99<CR>", ":99d<CR>", ":2,99d<CR>", ":foo<CR>x", ":s/(/x/<CR>", ":%s/[/x/<CR>", ":%s/*/x/<CR>", ":'zd<CR>"])
many("set", E, [":set sw=2<CR>>>", ":set sw=2 et<CR>>>", ":set noet<CR>>>", ":set noet ts=4 sw=4<CR>>>>>", ":set et sw=3<CR>>>>>", ":set noai<CR>ox<Esc>", ":set noai<CR>ccx<Esc>"], start=(1, 1))
# --- macros and repeat ---------------------------------------------------------------------
def macro(name, text, regs, keys, start=(1, 1)):
    CASES.append((name, text, keys, start, regs))

def filecase(name, text, keys, files, start=(1, 1)):
    CASES.append((name, text, keys, start, {}, files))

for label, reg, keys in [
    ("append bang", "A!\x1bj", "@a"), ("append bang", "A!\x1bj", "2@a"), ("append bang", "A!\x1bj", "3@a"), ("append bang", "A!\x1bj", "10@a"),
    ("append bang", "A!\x1bj", "@a@@"), ("append bang", "A!\x1bj", "@au"),
    ("delete word", "dw", "@a"), ("delete word", "dw", "2@a"), ("delete x down", "xj", "@aj@@"), ("empty", "", "@a"),
    ("insert", "ixx\x1b", "@au"), ("delete line", "dd", "@au"), ("indent", "Ix\x1bj", "jj@a"), ("indent", "Ix\x1bj", "jj@aj@@"),
    ("search", "/o\rx", "@a"), ("search", "/o\rx", "3@a"), ("find", "fox", "@a"), ("find", "f x", "@a;"), ("star", "*", "@a"),
    ("zero insert", "0iX\x1bj", "3@a"), ("normal cmd", "A!\x1bj", ":%normal @a<CR>"), 
    ("dot inside", "x.", "@a"), ("change word", "cwZ\x1bw", "@a@@"), ("visual", "vly", "@a$p"), ("put", "yyjp", "@a"),
    ("counted", "3x", "@a"), ("count in macro", "2dw", "@a"), ("undo whole macro", "xxx", "@au"), ("registers", "\"byw", "@aj\"bp"),
]:
    macro(f"macro {label} {keys}", E, {"a": reg}, keys)

many("dot repeat", E, ["dw.", "dw..", "dw3.", "d2w.", "d2w3.", "3dw.", "3dw2.", "x.", "ddj.", "dd.", "2dd.", "cwX<Esc>j.", "cwX<Esc>j0.", "ciwX<Esc>j.", "yyp.", "yyp3.", "J.", "3J.", "rx.", "rxj.", "3rx.", "~.", "3~.", "~j.", "gUiwj.", "gUUj.", ">>.", ">>j.", ">>..", "ox<Esc>.", "Ox<Esc>.", "ix<Esc>.", "ax<Esc>.", "Ax<Esc>.", "Ix<Esc>.", "Ax<Esc>j.", "Ax<Esc>jj.", "A;<Esc>jA!<Esc>.", "dwu.", "dwu<U>..", "ddu.", "cwX<Esc>u.", "xu.", "xuu.", "x<U>.<U>u", "x<U>.<U>u.", "x<U>.<U>.<U>u", "x<U>.<U>.<U>uu", "x<U>.<U>.<U>uuu", "dap.", "dip.", "di(.", "ci(X<Esc>j.", "d/two<CR>.", "d/two<CR>u.", "dfe.", "dfe;.", "dtt.", "ytwp.", "x\"ap.", "\"add.", "\"ayy\"ap.", "\"ayyj\"ap.", "yy\"0p.", "vjd.", "vld.", "vlU.", "vlUj.", "Vd.", "Vjd.", "Vj>.", "Vj>j.", "vlcX<Esc>j.", "vlcX<Esc>j0.", "vly.", "vlyp.", "viwcX<Esc>j.", "viwUj."])
many("undo", E, ["x", "xu", "x<U>xu", "x<U>xuu", "x<U>xu<C-r>", "x<U>xuu<C-r>", "x<U>xuu<C-r><C-r>", "x<U>xuuu", "x<U>x<U>xuu<C-r>x", "ddu", "dd<U>jddu", "dd<U>jdduu", "dd<U>jdduu<C-r>", "dd<U>jdduu<C-r><C-r>", "dwu", "cwX<Esc>u", "cwX<Esc>u<C-r>", "iabc<Esc>u", "iabc<Esc>ux", "iabc<Esc>uu", "oabc<Esc>u", "oabc<CR>def<Esc>u", "2dd3u", "x<U>x<U>x<U>3u", "x<U>x<U>x<U>3u<C-r>", "x<U>x<U>x<U>3u2<C-r>", "3x3u", "x<U>jxu", "xj<U>xuu", "jx<U>kxuu", "jxuk", "jjxu", "Gxu", "$xu", "$x<U>$xu", "J<U>xu", "Ju", "J<U>Ju", "dd<U>jpuu", "dd<U>pu", "dd<U>Pu", "ywPu", "yyp<U>3.uu", ":s/o/0/<CR>u", "dw<U>wu", "dw<U>w<U>dwu", "dw<U>w<U>dwuu", "3dwu", "Gddu", "Gdd<U>u<U>u", "dd<U>Gu", "dd<U>Guu", "dd<U>Gp", "dd<U>G<U>pu", "dd<U>G<U>puu", "xw<U>xbu", "xw<U>xbuu", "xw<U>xbuu<C-r>"])

# --- round 20: numbers, jumps, marks, registers, sentences, folds ---------------------------
N = "x 7 y\nfoo-5 bar\n0x0f 0b101 007\n-1\nabc9def 12\n99 a-9\n"
many("ctrl-a ctrl-x", N, ["<C-a>", "<C-x>", "5<C-a>", "5<C-x>", "$<C-a>", "w<C-a>", "j<C-a>", "j<C-x>", "jw<C-a>", "jjw<C-a>", "jjwww<C-a>", "jjwww<C-x>", "jjw<C-x>", "jjww<C-a>", "jjww<C-x>", "jjj<C-a>", "jjj<C-x>", "jjj3<C-x>", "jjjj<C-a>", "jjjj$<C-a>", "jjjjj<C-a>", "jjjjj<C-x>", "jjjjjw<C-a>", "jjjjj$<C-a>", "100<C-a>", "100<C-x>", "<C-a>.", "<C-a>j.", "3<C-a>j.", "j5<C-x>j.", "<C-a><C-a><C-a>", "<C-x><C-x><C-x><C-x>", "<C-a>u", "<C-a>uu", "<C-a>u<C-r>", "3<C-a>u", "1000000<C-a>", "99999999<C-a>"])
many("ctrl-a visual", N, ["V<C-a>", "Vj<C-a>", "Vjj<C-a>", "Vjj<C-x>", "Vjjj3<C-a>", "Vjjg<C-a>", "Vjjg<C-x>", "VGg<C-a>", "VG<C-a>", "vj<C-a>", "vl<C-a>", "v$<C-a>", "vjg<C-a>", "Vjj2g<C-a>", "<C-v>jj<C-a>", "<C-v>jlg<C-a>", "Vj<C-a>.", "Vj<C-a>gv<C-a>", "Vjjj<C-a>u"])
many("ctrl-a hex and bin", "0xff 0XFF 0b11 0B1 0x0 0xg\n-0x1 0xdeadbeef 0b1111111111111111111111111111111111111111111111111111111111111111\n", ["<C-a>", "w<C-a>", "ww<C-a>", "www<C-a>", "wwww<C-a>", "wwwww<C-a>", "<C-x>", "w<C-x>", "ww<C-x>", "www<C-x>", "wwww<C-x>", "j<C-a>", "jw<C-a>", "jww<C-a>", "j<C-x>", "jw<C-x>", "jww<C-x>"])
many("ctrl-a word chars", "a1 a-1 -a1 a_1 x-5y 3-4 12-13 1-1 v1.2.3 1.5\n", ["<C-a>", "w<C-a>", "ww<C-a>", "www<C-a>", "wwww<C-a>", "wwwww<C-a>", "wwwwww<C-a>", "wwwwwww<C-a>", "wwwwwwww<C-a>", "wwwwwwwww<C-a>", "w<C-x>", "ww<C-x>", "www<C-x>", "wwwww<C-x>", "wwwwww<C-x>", "wwwwwwwww<C-x>", "$<C-a>", "$<C-x>", "5|<C-a>", "5|<C-x>", "10|<C-a>"])

J10 = "".join(f"{i} line\n" for i in range(1, 11))
many("jumplist", J10, ["3G5G<C-o>", "3G5G<C-o><C-o>", "3G5G<C-o><C-i>", "3G5G<C-o><C-o><C-i>", "3G5G<C-o><C-o><C-i><C-i>", "3G5G8G<C-o><C-o>", "3G5G8G<C-o><C-o><C-o>", "3G5G8G<C-o><C-o><C-o><C-o>", "3G5G8G<C-o><C-o><C-i><C-i>", "3G5G8G2<C-o>", "3G5G8G3<C-o>", "3G5G8G3<C-o>2<C-i>", "3G5G8G<C-o><C-o>10G<C-o>", "3G5G8G<C-o><C-o>10G<C-o><C-o>", "G<C-o>", "G<C-o><C-i>", "<C-o>", "<C-i>", "5G<C-o>j<C-o>", "5G8G<C-o>j<C-i>", "5G''", "5G8G''", "5G8G''''", "5G8G'''", "5G8G``", "5G8G````", "5Gjj''", "5Gjj``", "5Gjj'''", "3Gjj5Gk''", "gg<C-o>", "3GG<C-o>", "3GGgg<C-o><C-o>", "3Ggg<C-o>", "3G<C-o>G<C-i>",
    "/5<CR>/8<CR><C-o>", "/5<CR>/8<CR><C-o><C-o>", "/5<CR>/8<CR><C-o><C-o><C-i>", "/5<CR>n<C-o>", "/ l<CR>n<C-o>", "/ l<CR>nn<C-o><C-o>", "/ l<CR>nnN<C-o>", ":5<CR>:8<CR><C-o>", ":5<CR>:8<CR><C-o><C-o>", ":5<CR>:8<CR><C-o><C-o><C-i>", "mb5G`b<C-o>", "5Gma8G'a<C-o>", "5Gma8G`a<C-o><C-o>", "5Gma8G`a<C-o><C-i>", "3GmaG'a<C-o>", "H<C-o>", "L<C-o>", "M<C-o>", "L<C-o>M<C-o>", "}<C-o>", "5G}<C-o>", "5G{<C-o>", "5G%<C-o>", "*<C-o>", "*<C-o><C-i>", "*#<C-o>", "#<C-o>", "5Gjjjdd<C-o>", "5Gjjjdd<C-o><C-o>", "3G5G<C-o>dd<C-i>", "3G5Gdd<C-o>", "3G5Gdd<C-o><C-o>", "3G5Gdk<C-o>", "d5G<C-o>", "3Gd5G<C-o>", "y5G<C-o>", "3Gy5G<C-o>", "3GVGd<C-o>", "3GG<C-o>x", "3GG<C-o>3<C-i>", "3GG<C-o>0<C-i>"])
many("marks", J10, ["majjd'a", "majjy'ap", "majj`a", "majjd`a", "jmajjmbgg:'a,'bd<CR>", "jmajjmb'bd'a", "jmaddgg'a", "jmajddgg'a", "jmajddgg'ax", "jjmaggOx<Esc>'a", "jjmaggOx<Esc>'ax", "jjmaggddj'ax", "jjmaggdd'ax", "jjmaggddG'ax", "3Gma5G`a", "3Gma5G'a", "3G$ma5G`a", "3Gl$maG`a", "3G$maG'a", "mA3G'A", "3GmA5GmB'A'B", "3GmA5G`A", "3G'A", "'a", "`a", "ma`a", "majd'a", "ma3Gd'a", "mjg`a", "3Gmaggd`a", "3Gmagg3ld`a", "3Gmaggy'ap", "3Gmaggy`ap", "3Gmaggy`aP", "gg5l3Gma$d`a", "3GmaGd'ap",
    "yyp`[x", "yyp`]x", "yyjp'[x", "yyjp']x", "3yyp`[x", "3yyp`]x", "yw`]x", "yw`[x", "j3yy`]x", "j3yy`[x", "jyy`]", "3jyy`]", "wyw`]x", "wywG`]x", "yiw`]x", "ywG`]", "jyw`]", "dd`[", "dd`]", "jdd`[", "jdd`]", "2jdd`[x", "3jdw`[x", "wdw`[x", "wdw`]x", "jcwX<Esc>`[x", "jcwX<Esc>`]x", "jcwX<Esc>gg`.x", "jcwXY<Esc>gg`^x", "jcwXY<Esc>gg'^", "jAXY<Esc>gg`^x", "jAXY<Esc>gg'.x", "jAXY<Esc>gg`[x", "jAXY<Esc>gg`]x", "jAXY<Esc>gg`]ix<Esc>", "jAXY<Esc>ggjgix<Esc>", "jAXY<Esc>gggix<Esc>", "jAXY<Esc>ggg`^x", "ox<Esc>`[x", "ox<Esc>`]x", "ox<CR>y<Esc>`[x", "ox<CR>y<Esc>`]x", "ox<CR>y<Esc>gg`.x", "3ox<Esc>`[x", ">>`[x", "jj>>`]x", "jj>jgg`[", "jj>jgg`]", "jj>jgg`>", "Vjy`>", "Vjy'<", "vjy`>", "vjy`<", "vjyG`<x", "gg`>", "gg`<", "jvly`<x", "jvly`>x", "jVjd`<", "jVjd`>", "jVjd'>",
    "g;", "xg;", "jxg;", "jx<U>jjx<U>g;", "jx<U>jjx<U>g;g;", "jx<U>jjx<U>g;g;g,", "jx<U>jjx<U>g;g;g;", "jx<U>jjx<U>g;g,", "jx<U>jjx<U>2g;", "jx<U>jjx<U>3g;", "x<U>3Gxg;", "xg;g;", "xg;g,", "3Gxg,", "jx<U>jjx<U>ggg;", "jx<U>jjx<U>gg2g;", "ix<Esc>g;x", "jix<Esc><U>jjix<Esc><U>g;g;x", ])
many("marks and ranges", J10, ["jmajjmb`aia<Esc>`b", "jmajjmb`a:'a,'bd<CR>", "jmajjmb:'a,'bm0<CR>", "jmajjmb:'a,'bt$<CR>", "jmajjmb:'a,'by<CR>P", "jmajjmb:'a,'b>", "jmajjmb:'a,'b<", "jmajjmb:'a;+1d<CR>", "jmajjmb:'a+1,'b-1d<CR>", "jmajjmb:'b,'ad<CR>", "jmajjmb:'a,'bj<CR>", "jmajjmb:'a,'bs/ /_/<CR>", "jmajjmb:'a,'bnormal Ax<CR>", "jmajjmb:'a,'bg/2/d<CR>", "jmajjmb:'a,'bsort!<CR>", "jmajjmb:'a<CR>", "jmajjmb:'b<CR>", "jmajjmb:'a,.d<CR>", "jjmajj:'a,.d<CR>", "jjmajj:'a,.-1d<CR>", "jjmajj:.,'ad<CR>", "jjmajj:.-1,'a+1d<CR>", "jj:k a<CR>gg'a", "jj:ka<CR>gg'ax", "jj:mark b<CR>gg'bx", "jj:'<,'>d<CR>", "jjVj<Esc>gg:'<,'>d<CR>", "jjVj<Esc>gg:'<d<CR>", "jjvj<Esc>gg:'<,'>d<CR>", "jj<C-v>j<Esc>gg:'<,'>d<CR>", "jjVj:d<CR>", "jjVj:y<CR>P", "jjVj:>", "jjVj:norm Ax<CR>", "jjVj:s/ /_/<CR>", "jjVj:g/1/d<CR>", "jjVj:m0<CR>", "jjVj:t$<CR>", "jjVj:j<CR>", "jjVj:sort!<CR>", "jjVj<Esc>:*d<CR>"])
many("registers 2", W, ['"qyy"qp', '"_ddp', '"_dwp', 'yy"_ddP', 'yw"_dwP', '"0p', 'ywdw"0P', 'ywjyy"0p', 'dd"1p', 'ywdd"0p"1p', '"-p', 'dw"-p', 'ddjdw"-p"1p', 'dwdd"-p"1p', 'yyjp"1p', '"1p"2p', 'dd<U>dd<U>dd<U>"1p"2p"3p', 'dd<U>dd<U>dd<U>"1p<U>u.u.', 'dd<U>dd<U>dd<U>"1p..', 'dd<U>dd<U>dd<U>"1p<U>u.u.u.', 'dd.', 'dd..', 'dd...', '"add"Add"ap', '"ayyj"Ayy"ap', '"ayw"Ayy"ap', '"ayy"Ayw"ap', '"ayw"Aywj"ap', '"ayw"Ayw"ap', '"ayw"bywj"bp"ap', '"ayyj"byy"ap"bp', '"Ayy"ap', '"Ayw"ap', 'yw"Ayw"ap', '"ayyj"Aywk"ap', '"a3yy"ap', '3"ayy"ap', '"a3dd"ap', '"a2dw"ap', '"adw"ap', '"adw<U>u"ap', '"ayy"ap"ap', '"ayy"aP', '"ayy2"ap', '"ayy"a2p', '"ayw"a3p', '"ayw"a3P', 'yiw"_diwp', '"_yy', 'yy"_yyp', '"ywP', 'A<C-r>"<Esc>', 'yyA<C-r>"<Esc>', 'ywA<C-r>0<Esc>', 'yw$a<C-r>a<Esc>', '"ayw$a<C-r>a<Esc>', 'iX<Esc>".p', 'iXY<Esc>".p', 'iXY<Esc>j".P', 'iXY<Esc>3".p', 'AXY<Esc>"."ap', 'ixy<Esc>j.".p', '/gam<CR>"/p', '/gam<CR>"/P', '/gam<CR>$"/p', '*"/p', 'wywj"0p', 'ywP"0p', 'yw"0P', 'yy"0p', 'yy"0P', 'yy"0p"0p', 'yw"_dd"0p', 'yiwviw"_dP', 'yiwviwp"0p', 'yiwviwp"1p', 'yiwviwp"-p', 'yiwviwp"-P', 'yiwjviwP"-P', 'yiwjviwP"0P', 'yiwjviwP"1P', 'yiwvjp"1P', 'yiwvjP"1P', 'yiwVjp"1P', 'yiwVjP"1P', 'yiwVp"1P', 'yyvp"1P', 'yyvp"-P', 'yyVjp"-P', 'yyjvp"1P', 'yyjvp"-P', 'yywvep"1P', 'dw<U>"_x<U>u', 'x"_xP', 'xp"-p', 'xxxx"-p', 'xxxx"1p', 'xjxj"-p', 'dwjdw"-p', 'dwjdwk"-p"1p', '"_dd"1p', 'dd"_dd"1p', 'dd<U>"_dd<U>"1p<U>u"1p', 'dd"1P"1P', 'ddjdd"1P"2P', 'ddjdd"1P"2P"3P', 'ddp"1p', 'ddk"1P', 'jdd"1P"1p', 'jyy"1P', 'jdd"2p', 'jdd"9p', '"5p', '"Ap', '"zp', '"z', 'yy"zp', '"zyy"zp', '"zyw"zP', '"zywj"zp', '"zydd', '"zdd"zp', '"zdd"1p', '"zdw"-p', '"zdw"zp', '"zdw"1p', '"zdd<U>"zp<U>u"1p', 'y$"0P', 'yj"0P', 'yjP', 'yjjp', 'yGP', 'yGGp', '"ayj"ap', '"ay$"aP', 'ywe"ayw"Aywe"ap', '"AYp', '"Ayyp', '"Ayyp"Ayyp', '"ayy"Ayy"Ayy"ap', '"ayyj"Ayy"AyyG"ap', '"ayyj"Ayy"AyyG"aP', '"a3yyG"aP', '"a3yyG"ap', '"a3yyG"a2p', '"ay3jG"ap', '"adjp', '"adj"ap', '"adj"aP', '"ad3j"ap', '"ayy"ayy"ap', '"ayy"ayyj"ap'])
many("put variants", "ab\ncd\nef\n", ["yyjgp", "yyjgP", "yyjgpix<Esc>", "yyjgPix<Esc>", "yy3gp", "yyj3gPix<Esc>", "ylgp", "ylgpix<Esc>", "ylgPix<Esc>", "y$gpix<Esc>", "yl3gpix<Esc>", "yy]p", "yy[p", "yyj]p", "yyj[p", "jyy]p", "jyy[P", "yl]p", "yl[p", "yy3]p", "ylj]p", ">>yyj]p", "yyj>>]p", "j>>yyk]p", "j>>yyk[p", "j>>yyk[P", "yyjj>>]p", "yyjj>>[p", "yylp", "yylP", "yylgp", "xgp", "xgP", "xgpix<Esc>", "ddgpix<Esc>", "ddGgp", "ddGgPix<Esc>", "yyGgp", "yyGgpix<Esc>", "yyGgPix<Esc>", "yyGgP"])
many("insert ctrl-r", "ab\ncd\nef\n", ["yyA<C-r>0<Esc>", "yyA<C-r><C-r>0<Esc>", "yyA<C-r><C-o>0<Esc>", "yyA<C-r><C-p>0<Esc>", "ywA<C-r>0<Esc>", "yyj3A<C-r>0<Esc>", "yyjI<C-r>0<Esc>", "yyjA<C-r>0x<Esc>", "yyjA<C-r>0x<Esc>.", "\"ayw\"bylA<C-r>a<C-r>b<Esc>", "\"ayyA<C-r>a<C-r>a<Esc>", "dwA<C-r>-<Esc>", "ddA<C-r>1<Esc>", "A<C-r>.<Esc>", "ixy<Esc>A<C-r>.<Esc>", "ixy<Esc>jA<C-r>.<Esc>", "/cd<CR>A<C-r>/<Esc>", "A<C-r>_<Esc>", "\"_ddA<C-r>_x<Esc>", "yyA<C-r>\"<Esc>", "A<C-r>a<Esc>", "yy:<C-r>0<CR>", "yw:s/<C-r>0/X/<CR>", "yw/<C-r>0<CR>x", "yw:<C-r>0<BS><BS>d<CR>", "yiw:s/<C-r><C-w>/Z/<CR>", "w:s/<C-r><C-w>/Z/<CR>", "yw:s/<C-r>\"/Z/<CR>", "yw:s/\\<<C-r><C-w>\\>/Z/<CR>"])
many("sentence objects", "Hello world. How are you?  Fine! Ok.\nNext line here. And more.\n\nPara two. Another sentence\ncontinues here. End.\n", ["dis", "das", "wdis", "wdas", "wwwwdis", "wwwwdas", "wwwwwwdis", "wwwwwwdas", "$dis", "$das", "yisP", "yasP", "cisX<Esc>", "casX<Esc>", "cisX<Esc>.", "d2is", "d2as", "d3is", "d3as", "vis<Esc>x", "visd", "vasd", "visisd", "vasasd", "vis2isd", "visasd", "jdis", "jdas", "jwwdis", "jwwdas", "jwwwwwwdis", "jjdis", "jjdas", "jjjdis", "jjjdas", "jjjwwwwdis", "jjjwwwwdas", "jjjjdis", "jjjjdas", "jjjjwwdis", "jjjjwwwdas", "G$das", "G$dis", "GdisX", "Gdas", "d)", "d(", "wd)", "wwwwwd)", "wwwwwwd(", "wwwwwwwwd(", "$d(", "$d)", "j$d)", "jd)", "jd(", "jjjd(", "jjjd)", "Gd(", "G$d(", ")", "))", ")))", "))))", "2)", "(", "$(", "$((", "$(((", "j(", "jj(", "jjj(", "jjjj(", "G(", "G((", "G)", "3)", "3(", "9)", "9(", "y)P", "y(P", "wwwy)P", "ci)X<Esc>", "c)X<Esc>", "wwwc)X<Esc>", "dis.", "das.", "d)."])
many("sentence objects 2", "One.  Two.   Three? Four!\nFive.\n    Six. Seven.\n\nEight  nine.\n", ["dis", "das", "fTdis", "fTdas", "fTd)", "fTd(", "$dis", "$das", "wdis", "wdas", "wwdis", "wwdas", "lllllldis", "llllllldas", "llllllldis", "6ldas", "7ldas", "8ldas", "7ldis", "8ldis", "9ldis", "9ldas", "10ldis", "10ldas", "jdis", "jdas", "jjdis", "jjdas", "jjwdis", "jjwdas", "jjwwdis", "jjwwdas", "jjjdis", "jjjdas", "jjjjdis", "jjjjdas", "Gdis", "Gdas", "G$dis", "G$das", "Vjis", "vi)", "vas", "vasas", "vasasas", "visis", "visisis", "vasisd", "visasd", "d3is", "d3as", "2d2as", "d4as", "d5as", "d6is"])
many("sentence abbreviations", "See Mr. Smith. He said \"No.\" Then (maybe.) left... Wow!\n", ["dis", "das", "wwdis", "wwdas", "fHdis", "fHdas", "fNdis", "fNdas", "fTdis", "fTdas", "fmdis", "fmdas", "fWdis", "fWdas", "$dis", "$das", "fHd(", "fHd)", "fNd(", "fNd)", "fTd(", "fTd)", "fWd(", "fWd)", ")", "))", ")))", "))))", ")))))", "))))))", "$(", "$((", "$(((", "$((((", "$(((((", "$((((((", "fN(", "fN)", "fm(", "fm)"])

FO = "a\nb\nc\nd\ne\nf\ng\n"
many("folds", FO, ["zfj", "zfjj", "zfjjj", "zfjjjj", "zfjjx", "zfjx", "zfjdd", "zfjD", "zfjyyp", "zfjyyGp", "zfjyyP", "zfjp", "zfj>>", "zfjgUU", "zfjJ", "zfjjdd", "zfjddu", "zfjzo", "zfjzox", "zfjzojx", "zfjzojjx", "zfjzoj", "zfjzojj", "zfjzc", "zfjzozc", "zfjzozcj", "zfjzozcjx", "zfjzoza", "zfjzaza", "zfjzazaj", "zfjzaj", "zfjzAj", "zfjzO", "zfjzv", "zfjzR", "zfjzRj", "zfjzM", "zfjzRzM", "zfjzMj", "zfjzd", "zfjzdj", "zfjzE", "zfjzEj", "zfjzEdd", "zfjzfj", "zfjzfjj", "zfjzfjjj", "jzfjk", "jzfjdd", "jzfjggjdd", "jzfjgg2j", "jzfjggjjdd", "jzfjggjjx", "jzfjggjjjx", "jzfjGkx", "jzfjGkkx", "jzfjGkkkx", "jzfjGkkkkx", "zfjjzfjk", "zfjjzfjkdd", "zfjjzfjgg2jx", "zfjjzfjzoggjx", "zfjjzfjggjjx", "zfjjzfjzRggjjx", "zfjjzfjzRggjjjx", "zf2j", "zf2jx", "zf2jj", "zf2jjx", "zf2jdd", "2zfj", "zfG", "zfGx", "zfGj", "zfGdd", "zfGyy", "Gzfk", "Gzfkx", "Gzfkdd", "Gzfkk", "Gzfkkx", "zfipj", "zfap", "zfipdd", "zfipzo", "zfipzoj", "zfipzojx", "zfjzfjx", "zfjzfjj", "zfjzfjzo", "zfjzfjzojx", "zfjzojzfjzcggj", "zfjzojzfjzcggjx", "jzfjzoggzfj", "jzfjzoggzfjzojx", "zfjzfjzcj", "zFj", "zFx", "zFjj", "3zF", "3zFj", "zfjzo[zx", "zfjzo]zx", "zfjzojjzfjzo[zx", "zfjzo]zmx", "zfjzo]zdd", "zfjzojjzfj]z", "zfjzojjzfj[z", "zfjzojjzfjzojk[zx", "zfjzojjzfj]zx", "zfjzo]zjx", "zfjzojzjx", "zfjzojjzfjzoggzjx", "zfjzojjzfjzoggzjzjx", "zfjzojjzfjzoGzkx", "zfjzojjzfjzoGzkzkx", "zfjzojjzfjzoGzkzkzkx", "zfjzojjzfjzoggzj", "zfjzojjzfjzoggzjzj", "zfjzojjzfjzoGzk", "zfjzojjzfjzoGzkzk", "zfjzojjzfjzoGzkzkzk", "zfjzojjzfjzoggzjdd", "zfjzojjzfjzoGzkdd", "zfjzojjzfjzoggzjzjdd", "zfjzojjzfjzoGzkzkdd", "jzfjzoggzjzfjzojzjx", ":2,3fold<CR>", ":2,3fold<CR>j", ":2,3fold<CR>jj", ":2,3fold<CR>jx", ":2,3fold<CR>jdd", ":2,3fold<CR>:2foldopen<CR>jx", ":2,3fold<CR>:2foldopen<CR>:2foldclose<CR>jx", ":2,3fold<CR>:%foldopen<CR>jjx", ":2,3fold<CR>:%foldopen<CR>:%foldclose<CR>jjx", ":2,3fold<CR>:%foldopen!<CR>jx", ":2,3fold<CR>:2,3foldopen<CR>jx", ":2,4fold<CR>:3,4fold<CR>jx", ":2,4fold<CR>:3,4fold<CR>:3foldopen<CR>jx", ":2,4fold<CR>:3,4fold<CR>:2foldopen<CR>jx", ":2,4fold<CR>:3,4fold<CR>:2foldopen<CR>jjx", ":2,4fold<CR>:3,4fold<CR>:2foldopen!<CR>jjjx", ":2,4fold<CR>:3,4fold<CR>:%foldopen!<CR>jjjx", ":2,4fold<CR>:3,4fold<CR>zRjjjx", ":2,4fold<CR>:3,4fold<CR>zRzMjx", ":2,4fold<CR>:3,4fold<CR>zRzcjx", ":2,4fold<CR>:3,4fold<CR>zRjzcjx", ":2,4fold<CR>:3,4fold<CR>zRjjzcjx", ":2,4fold<CR>:3,4fold<CR>zRjjzCjx", ":2,4fold<CR>:3,4fold<CR>zRjjzCjzojx", ":2,4fold<CR>:3,4fold<CR>zRjjzCjzOjx", ":2,4fold<CR>:3,4fold<CR>zRjjzCjzOjjx", ":2,4fold<CR>:3,4fold<CR>zMjx", ":2,4fold<CR>:3,4fold<CR>zMzojx", ":2,4fold<CR>:3,4fold<CR>zMzojjx", ":2,4fold<CR>:3,4fold<CR>zMzOjjx", ":2,4fold<CR>:3,4fold<CR>zMjzojx", ":2,4fold<CR>:3,4fold<CR>zMjzojjx", ":2,4fold<CR>:3,4fold<CR>zMjzOjjjx", ":2,4fold<CR>:3,4fold<CR>zMjzOjx"])


def filemany(prefix, text, items):
    for files in ({"other.txt": "o1\no2\n", "empty.txt": "", "nonl.txt": "n1\nn2", "out.txt": "existing\n"}, {"other.txt": "o1\no2\n", "empty.txt": "", "nonl.txt": "n1\nn2"}):
        for keys in items:
            filecase(f"{prefix} {'with out ' if 'out.txt' in files else ''}{keys}", text, keys, files)


# --- round 20b: ex, search, options, counts, repeat, block -------------------------------------
S2 = "alpha beta\nBeta gamma\nalpha alpha alpha\n  indented line\nlast; line, here\n"
many("substitute flags", S2, [":s/a/X/<CR>", ":s/a/X/g<CR>", ":%s/a/X/g<CR>", ":%s/A/X/gi<CR>", ":%s/a/X/gI<CR>", ":set ic<CR>:%s/A/X/g<CR>", ":set ic<CR>:%s/A/X/gI<CR>", ":set ic scs<CR>:%s/a/X/g<CR>", ":set ic scs<CR>:%s/A/X/g<CR>", ":%s/a/X/gn<CR>", ":%s/a/X/n<CR>x", ":3s/a/X/g 2<CR>", ":s/a/X/ 2<CR>", ":%s/a/X/ 3<CR>", ":1,2s/a/X/g 5<CR>", ":%s/\\<a/X/g<CR>", ":%s/a\\>/X/g<CR>", ":%s/a*/X/g<CR>", ":%s/a*/X/<CR>", ":%s/x*/-/g<CR>", ":%s/$/!/<CR>", ":%s/^/>/<CR>", ":%s/^\\s\\+//<CR>", ":%s/\\s\\+$//e<CR>", ":%s/\\(a\\)\\(l\\)/\\2\\1/g<CR>", ":%s/a/\\r/g<CR>", ":%s/a/\\n/g<CR>", ":%s/a/\\t/g<CR>", ":%s/a/\\\\/g<CR>", ":%s/a/\\&/g<CR>", ":%s/a/&&/g<CR>", ":%s/a/~/g<CR>", ":%s/a/X/<CR>:%s/b/~Y/<CR>", ":%s/\\(a\\)/\\0\\0/g<CR>", ":%s/alpha/\\u&/g<CR>", ":%s/alpha/\\U&/g<CR>", ":%s/alpha/\\U&\\E!/g<CR>", ":%s/\\(.\\)\\(.*\\)/\\u\\1\\L\\2/<CR>", ":%s/\\w\\+/\\u&/g<CR>", ":%s/\\w\\+/\\l&/g<CR>", ":%s/[aeiou]/\\U&/g<CR>", ":%s/a\\|e/_/g<CR>", ":%s/\\v(a|e)/_/g<CR>", ":%s/\\va+/_/g<CR>", ":%s/\\v<a/_/g<CR>", ":%s/\\Va.b/_/<CR>", ":%s/a\\{2}/_/g<CR>", ":%s/a\\{-1,}/_/g<CR>", ":%s/\\%1la/_/<CR>", ":%s/a\\zsl/_/<CR>", ":%s/al\\zep/_/<CR>", ":%s/\\d//e<CR>", ":%s/;\\|,/./g<CR>", ":%s/\\.\\|;/_/g<CR>", ":%s/[^a-z]/_/g<CR>", ":%s/[[:upper:]]/_/g<CR>", ":%s/[[:space:]]\\+/_/g<CR>", ":%s/\\%[abc]/_/<CR>", ":%s#a#/#g<CR>", ":%s+a+/+g<CR>", ":%s/a/X/g|%s/X/a/g<CR>", ":%s/a/X/ | %s/b/Y/<CR>", ":%s/zzz/X/<CR>", ":%s/zzz/X/e<CR>x", ":s/a/X/g<CR>j:&&<CR>", ":s/a/X/<CR>j&", ":s/a/X/<CR>jg&", ":s/a/X/<CR>:%&&<CR>", ":s/a/X/g<CR>:%&&<CR>", ":s/a/X/g<CR>:%&<CR>", ":%s/a/X/g<CR>:~<CR>", ":%s/a/X/<CR>/b<CR>:~<CR>", ":s/a/X/<CR>:s<CR>", ":s/a/X/g<CR>:s<CR>", ":s/a/X/g<CR>:sg<CR>", ":s/a/X/<CR>:sr<CR>", ":%s/a/X/<CR>u", ":%s/a/X/<U>u<C-r>", ":%s/a/X/g<CR>:undo<CR>", ":%s/a/X/g<CR>:redo<CR>", ":s/\\(alpha\\) \\(beta\\)/\\2 \\1/<CR>", ":s/alpha\\ beta/_/<CR>", ":s/ /_/g<CR>", ":s/\\//_/<CR>", ":s/;/\\//<CR>", ":%s/a/b/g|s/b/c/g<CR>", ":2,3s/^/#/<CR>", ":2;+1s/^/#/<CR>", ":.,+2s/^/#/<CR>", ":.,$s/a/_/g<CR>", ":$s/a/_/<CR>", ":0s/a/_/<CR>", ":%s/\\%V/_/<CR>", ":s/a\\@=/_/<CR>", ":s/\\(l\\)\\@<=p/_/<CR>", ":s/a\\@!/_/g<CR>", ":%s/\\<\\(\\w\\)\\(\\w*\\)\\>/\\u\\1\\2/g<CR>"])
many("global", S2, [":g/a/d<CR>", ":g!/a/d<CR>", ":v/a/d<CR>", ":g/a/s/a/X/g<CR>", ":g/a/normal Ax<CR>", ":g/a/normal dd<CR>", ":g/a/t.<CR>", ":g/a/t$<CR>", ":g/a/m0<CR>", ":g/^/m0<CR>", ":g/^/t.<CR>", ":g/a/j<CR>", ":g/a/,+1j<CR>", ":g/a/-1j<CR>", ":g/a/.,+1d<CR>", ":g/a/+1d<CR>", ":g/a/-1d<CR>", ":g/a/>><CR>", ":g/a/y A<CR>:$put a<CR>", ":g/a/d A<CR>:$put a<CR>", ":2,3g/a/d<CR>", ":2,4v/a/d<CR>", ":g#a#d<CR>", ":g+a+d<CR>", ":g/a\\|b/d<CR>", ":g/\\(a\\)\\1/d<CR>", ":g/a/d|s/e/E/<CR>", ":g/a/s/a/X/|s/l/L/<CR>", ":g/a/normal! ix<CR>", ":g/a/normal @a<CR>", ":g/a/normal .<CR>", ":g/a/normal ddp<CR>", ":g/a/m$<CR>", ":g/a/m.<CR>", ":g/a/m+1<CR>", ":g/a/co.<CR>", ":g/a/&&<CR>", ":g/a/&<CR>", ":g/a/s//X/<CR>", ":g/a/s//X/g<CR>", ":g//d<CR>", "/a<CR>:g//d<CR>", ":g/a/d<CR>u", ":g/a/d<U>u<C-r>", ":g/a/normal dd<CR>u", ":g/zzz/d<CR>", ":v/zzz/d<CR>", ":g/a/mark a<CR>:'a<CR>", ":g/a/k a<CR>'ax", ":g/line/d<CR>", ":g/^$/d<CR>", ":g/^\\s*$/d<CR>", ":g/;/normal 0D<CR>", ":g/a/s/$/!/<CR>", ":g/a/normal Atail<CR>", ":%g/a/d<CR>", ":.g/a/d<CR>", ":.,$g/a/d<CR>", ":g/a/d x<CR>", ":g/a/d x<CR>\"xp", ":g/a/d X<CR>\"xp", ":g/a/y X<CR>\"xp", ":g/a/sort<CR>", ":g/a/normal J<CR>", ":g/a/join<CR>", ":g/a/normal >><CR>", ":g/a/set sw=2|normal >><CR>", ":g/a/-1,+1s/$/!/<CR>"])
many("normal", S2, [":normal dd<CR>", ":normal Ax<CR>", ":%normal Ax<CR>", ":2,3normal Ix<CR>", ":%normal 0x<CR>", ":%normal! 0x<CR>", ":%norm dw<CR>", ":%norm 2dw<CR>", ":%norm cwX<CR>", ":%norm cwX\x1b<CR>", ":%normal ihello <CR>", ":%normal ahello<CR>", ":normal 3x<CR>", ":normal 3dd<CR>", ":normal \"ayy<CR>:$put a<CR>", ":normal ggdG<CR>", ":normal G<CR>x", ":normal! gg<CR>x", ":normal d<CR>", ":normal 2d<CR>", ":normal dd<CR>:normal u<CR>", ":normal yy<CR>p", ":normal yyp<CR>", ":%normal yyp<CR>", ":%normal .<CR>", "x:%normal .<CR>", ":%normal @q<CR>", ":%normal xp<CR>", ":%normal J<CR>", ":%normal >><CR>", ":%normal ==<CR>", ":%normal gUU<CR>", ":%normal ~<CR>", ":%normal 3~<CR>", ":%normal $x<CR>", ":%normal $r!<CR>", ":%normal vey<CR>", ":%normal veyP<CR>", ":%normal ver_<CR>", ":%normal VU<CR>", ":%normal A;<CR>", ":%normal 0i  <CR>", ":%normal 5|D<CR>", ":%normal f D<CR>", ":%normal /a<CR>x<CR>", ":%normal /alpha<CR>cwX<CR>", ":%normal *<CR>", ":%normal ma<CR>:'a<CR>", ":normal xxx<CR>u", ":normal xxx<U>u", ":normal Oabc<CR>", ":normal oabc<CR>", ":2normal! Ax<CR>", ":2,3normal Ax<CR>j", ":norm Ax|norm Ay<CR>"])
many("ex ranges", S2, [":2<CR>", ":$<CR>", ":.<CR>", ":+1<CR>", ":-1<CR>", ":+<CR>", ":++<CR>", ":.+2<CR>", ":$-1<CR>", ":2;+1d<CR>", ":2,+1d<CR>", ":/gamma/d<CR>", ":/gamma/,/last/d<CR>", ":/gamma/;/last/d<CR>", ":/alpha/;+1d<CR>", ":/alpha//gamma/d<CR>", ":?alpha?d<CR>", "G:?alpha?d<CR>", ":?alpha?,.d<CR>", "G:?alpha?;.d<CR>", ":2,$d<CR>", ":,2d<CR>", ":2,d<CR>", ":,d<CR>", ":;d<CR>", ":2;d<CR>", ":1,2,3d<CR>", ":1;2;3d<CR>", ":3,1d<CR>", ":3,1y<CR>P", ":0d<CR>", ":0,2d<CR>", ":1,0d<CR>", ":6d<CR>", ":1,6d<CR>", ":-1d<CR>", ":+10d<CR>", ":$+1d<CR>", ":.-1d<CR>", ":1,2d x<CR>\"xP", ":1,2d X<CR>\"xP", ":1,2y x<CR>\"xP", ":1,2d _<CR>p", ":2d 2<CR>", ":2d x 2<CR>\"xP", ":d 2<CR>", ":d3<CR>", ":2,3d 2<CR>", ":y 2<CR>P", ":y x 2<CR>\"xP", ":2,3y<CR>jP", ":2,3y<CR>Gp", ":2,3>><CR>", ":2,3<<CR>", ":>> 2<CR>", ":> 2<CR>", ":2,3> 2<CR>", ":2,3j<CR>", ":2,3j!<CR>", ":2,4j<CR>", ":j 3<CR>", ":j! 3<CR>", ":2,3m0<CR>", ":2,3m$<CR>", ":2,3m1<CR>", ":2,3m3<CR>", ":2,3m2<CR>", ":1m+1<CR>", ":1m.<CR>", ":$m-2<CR>", ":2,3t0<CR>", ":2,3t$<CR>", ":2,3t.<CR>", ":2,3t3<CR>", ":2,3co1<CR>", ":2,3copy 0<CR>", ":1,2t.|t.<CR>", ":2,3pu<CR>", ":2pu! x<CR>", "yy:pu<CR>", "yy:pu!<CR>", "yy:2pu<CR>", "yy:0pu<CR>", "yy:$pu<CR>", "yy:3pu!<CR>", "\"ayy:pu a<CR>", "\"ayy:2pu a<CR>", "\"ayy:pu! a<CR>", "yw:pu<CR>", "yw:pu!<CR>", ":2,3d|1<CR>", ":2,3d|s/a/b/<CR>", ":2d|2d<CR>", ":2ka<CR>:'ad<CR>", ":2mark a<CR>:'a,$d<CR>", ":2k a<CR>:'a<CR>", ":2,3sort<CR>", ":sort<CR>", ":sort!<CR>", ":sort i<CR>", ":sort n<CR>", ":sort u<CR>", ":%sort /[a-z]/<CR>", ":2,4sort!<CR>", ":%j<CR>", ":%j!<CR>", ":%d<CR>", ":%y<CR>P", ":%>><CR>", ":%t$<CR>", ":%m0<CR>", ":%norm A!<CR>", ":%s/a/b/|%s/b/c/<CR>", ":2,3retab<CR>", ":retab<CR>", ":set noet<CR>:retab!<CR>", ":set noet<CR>:retab<CR>", ":set noet ts=2<CR>:retab<CR>", ":set noet ts=2<CR>:retab!<CR>", ":4<CR>:retab<CR>", ":=<CR>", ":2=<CR>x", ":.=<CR>", ":$=<CR>", ":<CR>", ":<CR>x"])
filemany("file commands", S2, [":w out.txt<CR>", ":2,3w out.txt<CR>", ":2w out.txt<CR>", ":%w out.txt<CR>", ":w >> out.txt<CR>", ":2,3w >> out.txt<CR>", ":w! out.txt<CR>", ":2,3w! out.txt<CR>", ":w out.txt<CR>:w >> out.txt<CR>", ":2,3w out.txt<CR>:4,5w >> out.txt<CR>", ":w out.txt<CR>:w out.txt<CR>", ":2,3w<CR>", ":w>>out.txt<CR>", ":w >> out.txt<CR>:w >> out.txt<CR>", ":1,2w a.txt<CR>:3,4w b.txt<CR>:r a.txt<CR>:r b.txt<CR>", ":1w a.txt<CR>:r a.txt<CR>", ":1w a.txt<CR>:0r a.txt<CR>", ":1w a.txt<CR>:$r a.txt<CR>", ":2,3w a.txt<CR>:2r a.txt<CR>", ":2,3w a.txt<CR>:r a.txt<CR>:r a.txt<CR>", ":r nofile.txt<CR>", ":r nofile.txt<CR>x", ":2,3w a.txt<CR>:r a.txt<CR>u", ":2,3w a.txt<CR>:r a.txt<CR>x", ":2,3w a.txt<CR>:3r a.txt<CR>x", ":2,3w a.txt<CR>:3r a.txt<CR>ix<Esc>", ":2,3w a.txt<CR>:r a.txt|r a.txt<CR>", ":2,3w a.txt<CR>:2,3r a.txt<CR>", ":2,3w a.txt<CR>:g/a/r a.txt<CR>", ":2,3w a.txt<CR>:g/alpha/r a.txt<CR>", ":2,3w a.txt<CR>:%r a.txt<CR>", ":2,3w a.txt<CR>:$r a.txt<CR>x", ":2,3w a.txt<CR>:0r a.txt<CR>x", ":2,3w a.txt<CR>:0r a.txt<CR>Gx", ":r other.txt<CR>", ":$r other.txt<CR>", ":0r other.txt<CR>", ":2r other.txt<CR>", ":r other.txt<CR>x", ":r other.txt<CR>u", ":r other.txt<CR>:r other.txt<CR>", ":r other.txt<CR>.", ":r other.txt<CR>j.", ":r empty.txt<CR>", ":r empty.txt<CR>x", ":r nonl.txt<CR>", ":r nonl.txt<CR>x"])

# --- round 20c: search, options, counts, repeat, block, objects, misc --------------------------
Q = "foo bar foo\nbaz foo bar\nFoo qux foo\nbar\n  tail foo\n"
many("search offsets", Q, ["/foo/e<CR>", "/foo/e+1<CR>", "/foo/e-1<CR>", "/foo/b<CR>", "/foo/b+1<CR>", "/foo/s+1<CR>", "/foo/s-1<CR>", "/foo/+1<CR>", "/foo/-1<CR>", "/foo/;/bar/<CR>", "/foo/e;/bar/<CR>", "/foo/;/bar/e<CR>", "/bar/;/foo/;/qux/<CR>", "?foo?e<CR>", "G?foo?e<CR>", "G?foo?b+1<CR>", "G?foo?-1<CR>", "/foo/e<CR>n", "/foo/e<CR>nn", "/foo/e<CR>N", "/foo/+1<CR>n", "/foo/+1<CR>nn", "/foo/+1<CR>N", "/foo/e<CR>//<CR>", "/foo/e<CR>//e+1<CR>", "/foo/e<CR>//-1<CR>", "/foo/e<CR>/<CR>", "/foo/<CR>//e<CR>", "/foo/<CR>//e<CR>n", "d/foo/e<CR>", "d/foo/e+1<CR>", "d/foo/<CR>", "d/foo/b+1<CR>", "d/foo/+1<CR>", "d/foo/-1<CR>", "d/bar/;/foo/<CR>", "y/foo/e<CR>P", "c/foo/e<CR>X<Esc>", "d?foo?<CR>", "Gd?foo?e<CR>", "Gd?foo?+1<CR>", "/\\cFOO<CR>", "/\\cFOO<CR>n", "/\\CFoo<CR>", "/\\v(foo|baz)<CR>", "/\\v(foo|baz)<CR>nn", "/\\vba[rz]<CR>n", "/foo\\|qux<CR>nnn", "/\\<foo\\><CR>", "/\\<f<CR>nn", "/o\\{2}<CR>", "/\\(o\\)\\1<CR>", "/\\(o\\)\\1<CR>n", "/foo\\zs.<CR>", "/foo\\zs\\s<CR>", "/\\sfoo<CR>", "/^\\s\\+<CR>", "/foo$<CR>", "/foo$<CR>n", "/^foo<CR>", "/^$<CR>", "/\\n<CR>", "/o\\nb<CR>", "/bar\\nbaz<CR>", "/\\_s\\+tail<CR>", "/\\d<CR>", "/[a-c]ar<CR>", "/[^a-z ]<CR>", "/\\%2lfoo<CR>", "/\\%>2lfoo<CR>", "/\\%<3lfoo<CR>", "/\\%5cf<CR>", "/\\%^foo<CR>", "/bar\\%$<CR>", "/b\\(a\\)\\@=<CR>", "/\\(b\\)\\@<=a<CR>", "/foo\\(bar\\)\\@!<CR>", "/\\%(foo\\)<CR>", "/fo*<CR>", "/fo\\+<CR>", "/fo\\=<CR>", "/fo\\?<CR>", "/fo\\{1,2}<CR>", "/\\Vfoo<CR>", "/\\Vf.o<CR>", "/\\MF<CR>", "/foo.*bar<CR>", "/foo.\\{-}bar<CR>", "*", "#", "g*", "g#", "g*n", "g#n", "w*", "w#", "w*n", "$*", "$#", "2*", "3#", "*N", "*dd", "*x", "d*", "c*X<Esc>", "y*P", "jj*", "Gk#", "gg$*", "wwe*", "*:s//X/g<CR>", "/foo<CR>:s//X/g<CR>", "/foo<CR>:%s//X/<CR>", "/foo<CR>:g//d<CR>", "/foo<CR>:%s//&&/g<CR>", "/foo<CR>cgnX<Esc>", "/foo<CR>cgnX<Esc>.", "/foo<CR>cgnX<Esc>..", "/foo<CR>dgn", "/foo<CR>dgn.", "/foo<CR>gn<Esc>x", "/foo<CR>gnd", "/foo<CR>gny", "/foo<CR>gNd", "/foo<CR>ngnd", "/foo<CR>vgn<Esc>", "/foo<CR>ygnP", "gn", "dgn", "/foo<CR>wdgn", "/foo<CR>gnc<Esc>", "/foo<CR>:noh<CR>n", "/foo<CR>:noh<CR>x", "/foo<CR>/bar<CR>n", "/foo<CR>/bar<CR>N", "/foo<CR>?bar<CR>n", "/foo<CR>?bar<CR>N", "?foo<CR>n", "?foo<CR>N", "?foo<CR>nn", "G$?foo<CR>", "G$?foo<CR>nn", "/foo<CR>:set nows<CR>nnnnnn", "?foo<CR>:set nows<CR>nnnnnn", "/foo<CR>3n", "/foo<CR>3N", "/foo<CR>2/<CR>", "2/foo<CR>", "3/foo<CR>", "9/foo<CR>", "2?foo<CR>", "G2?foo<CR>", "d2/foo<CR>", "/foo/<CR>", "/foo/<CR>n", "/foo\\/<CR>", "/fo\\/<CR>", "/\\/<CR>", "/\\\\<CR>", "/.<CR>", "/\\.<CR>", "/*<CR>", "/\\*<CR>", "/[<CR>", "/\\[<CR>", "/\\~<CR>", "/foo\\<CR>", "/(foo)<CR>", "/\\(foo\\)<CR>", "/foo\\)<CR>", "/\\(foo<CR>", "/<CR>", "/<CR>n"])
many("search options", Q, [":set ic<CR>/FOO<CR>", ":set ic<CR>/FOO<CR>nn", ":set ic<CR>*", ":set ic<CR>#", ":set ic<CR>:s/FOO/X/<CR>", ":set ic<CR>:%s/FOO/X/g<CR>", ":set ic<CR>:g/FOO/d<CR>", ":set ic scs<CR>/Foo<CR>", ":set ic scs<CR>/foo<CR>nn", ":set ic scs<CR>:%s/Foo/X/g<CR>", ":set ic scs<CR>*", ":set ic scs<CR>jjw*", ":set ic scs<CR>/\\CFoo<CR>", ":set ic scs<CR>/\\cFoo<CR>", ":set ic scs<CR>/\\Sfoo<CR>", ":set noic scs<CR>/FOO<CR>", ":set scs<CR>/foo<CR>", ":set ic<CR>/\\CFOO<CR>", ":set ic<CR>:%s/\\CFOO/X/<CR>", ":set ws<CR>G/foo<CR>", ":set nows<CR>G/foo<CR>", ":set nows<CR>G/foo<CR>x", ":set nows<CR>?foo<CR>x", ":set nows<CR>G$n", ":set nows<CR>/foo<CR>nnnn", ":set nows<CR>/foo<CR>nnnnn", ":set nows<CR>d/foo<CR>", ":set nows<CR>:/foo/d<CR>", ":set nows<CR>Gk:/foo/d<CR>", ":set nows<CR>G:/foo/d<CR>", ":set nows<CR>G:?foo?d<CR>", ":set nows<CR>:?foo?d<CR>"])
many("set options", Q, [":set sw=2<CR>>>", ":set sw=8<CR>>>", ":set sw=0<CR>>>", ":set sw=0 ts=2<CR>>>", ":set ts=2<CR>>>", ":set ts=8 noet<CR>>>", ":set ts=8 noet sw=8<CR>>>", ":set ts=8 noet sw=4<CR>>>>>", ":set ts=8 noet sw=4<CR>>>>>>>", ":set ts=8 noet sw=4<CR>>><CR><<", ":set et<CR>>>", ":set noet<CR>>>", ":set invet<CR>>>", ":set et!<CR>>>", ":set noet ts=4<CR>A<Tab>x<Esc>", ":set et<CR>A<Tab>x<Esc>", ":set et ts=2<CR>A<Tab>x<Esc>", ":set et ts=2<CR>lA<Tab>x<Esc>", ":set et sw=2 ts=8<CR>A<Tab>x<Esc>", ":set noet ts=8<CR>A<Tab>x<Esc>", ":set noai<CR>jjA<CR>x<Esc>", ":set ai<CR>jjA<CR>x<Esc>", ":set noai<CR>Gox<Esc>", ":set ai<CR>Gox<Esc>", ":set ai<CR>GOx<Esc>", ":set noai<CR>GOx<Esc>", ":set noai<CR>Gccx<Esc>", ":set ai<CR>Gccx<Esc>", ":set noai<CR>GSx<Esc>", ":set ai<CR>GSx<Esc>", ":set ai<CR>G>>ox<Esc>", ":set ai<CR>G>>Ox<Esc>", ":set ai<CR>G>>A<CR>x<Esc>", ":set ai<CR>GA<CR><CR>x<Esc>", ":set ai<CR>GA<CR><Esc>x", ":set sw=3<CR>>>.", ":set sw=3<CR>3>>", ":set sw=3<CR>>j", ":set sw=3<CR>>G", ":set sw=3<CR>Vj>", ":set sw=3<CR>Vj2>", ":set sw=3<CR>Vj>.", ":set sw=3<CR>VG>gv<", ":set sw=3 et<CR>:%retab<CR>", ":set ts=3<CR>:retab 4<CR>>>", ":set ts=3<CR>>>:retab 4<CR>", ":set ts=3 noet<CR>>>>>>>:retab 4<CR>", ":set ts=3 noet<CR>>>>>>>:retab! 4<CR>", ":set ts=4<CR>:set ts?<CR>x", ":set sw?<CR>x", ":set ic?<CR>x", ":set ic!<CR>/FOO<CR>", ":set ic<CR>:set noic<CR>/FOO<CR>", ":set invic<CR>/FOO<CR>", ":set ic scs<CR>:set noscs<CR>/Foo<CR>nn", ":set sw=4 ts=4 et<CR>>>", ":set shiftwidth=2<CR>>>", ":set tabstop=2<CR>>>", ":set expandtab<CR>>>", ":set noexpandtab<CR>>>", ":set ignorecase<CR>/FOO<CR>", ":set smartcase ignorecase<CR>/Foo<CR>", ":set nu rnu<CR>x", ":set number<CR>x", ":set nonu<CR>x", ":set rnu<CR>x", ":set wrap<CR>x", ":set nowrap<CR>x", ":set wrap?<CR>x", ":set hls<CR>x", ":set nohls<CR>x", ":set is<CR>x", ":set bogus<CR>x", ":set sw=abc<CR>x", ":set sw=-1<CR>x", ":set nrformats=<CR><C-a>", ":set nf=alpha<CR><C-a>", ":set nf=unsigned<CR>$<C-x>"])
many("counts", Q, ["3~", "3J", "3p", "3P", "3yy", "3>>", "3gUU", "d3d", "3d2d", "2d3w", "d2}", "3o<Esc>", "3Ox<Esc>", "2ccx<Esc>", "3rx", "3Rxy<Esc>", "3gg", "3G", "3|", "3fo", "3;", "3fo3;", "3fo3,", "3%", "50%", "100%", "3H", "3L", "3^", "3$", "3-", "3+", "3_", "3w", "3W", "3b", "3B", "3e", "3E", "3ge", "3gE", "3h", "3l", "3j", "3k", "3<Space>", "3<BS>", "3<CR>", "3n", "/foo<CR>3n", "3N", "3*", "3#", "2u", "2<C-r>", "3.", "3@a", "3ix<Esc>", "3ax<Esc>", "3Ix<Esc>", "3Ax<Esc>", "3xp", "3x", "3X", "3dd", "3Y", "3D", "3C<Esc>", "3s<Esc>", "3S<Esc>", "3gJ", "3gi<Esc>", "3zz", "3<C-a>", "3<C-x>", "2gUU", "2g~~", "2guu", "2g??", "2gUgU", "2>>", "2<<", "2==", "2yy2p", "2yyjp", "2yyj2p", "2yw2P", "y3w", "y2yP", "3yyj2P", "d2fo", "d2to", "d2Fo", "d2To", "d2;", "d2|", "d3|", "d3G", "d3gg", "d2j", "d2k", "d2h", "d2l", "d2e", "d2b", "d2W", "d2B", "d2ge", "d2$", "d2_", "d2-", "d2+", "c2wX<Esc>", "c2eX<Esc>", "c2bX<Esc>", "c2jX<Esc>", "c3lX<Esc>", "c2$X<Esc>", "2D", "2C<Esc>", "2Y", "2S<Esc>", "2s<Esc>", "2x", "2X", "2~", "2J", "2gJ", "2r<CR>", "3r<CR>", "2R<Esc>", "2Rab<Esc>", "2Rab<BS><Esc>", "2ia<CR>b<Esc>", "2oa<CR>b<Esc>", "2Oa<CR>b<Esc>", "2A<Tab>x<Esc>", "2ix<C-w>y<Esc>", "2I<Esc>", "2a<Esc>", "10x", "100x", "99999x", "10dd", "10yyp", "10p", "10J", "10>>", "1d1d", "0x", "d0", "1000G", "1000gg", "1000|", "2d2d2d", "2d2d", "d2d2d", "2dd2.", "2.", "2dd.", "2dd3.", "3dd2.", "2x3.", "3x2.", "3.x", "2p3.", "yy2p3.", "2yy2p.", "A;<Esc>3.", "3A;<Esc>.", "3A;<Esc>2.", "3A;<Esc>j.", "2ix<Esc>j3.", "2ox<Esc>j.", "2ox<Esc>3.", "2Ox<Esc>.", "2cwX<Esc>w.", "2cwX<Esc>w3.", "cwX<Esc>w3.", "d2wj.", "d2wj3.", "2d2wj.", "3J.", "3J2.", "J3.", "3rxw.", "3rxw2.", "3~.", "3~2.", "3gUUj.", "3gUUj2."])
many("dot repeat 2", Q, ["gUiw.", "gUiwj.", "g~iw.", "guiw.", "g??", "g??.", "g??j.", ">>.", ">>j.", ">ip.", ">ipj.", ">>>>.", "<<.", ">>j<<.", "J.", "J..", "gJ.", "gJ..", "rx.", "rxl.", "rxj.", "r<CR>.", "Rab<Esc>.", "Rab<Esc>j.", "Rab<Esc>w.", "~.", "~~.", "5~.", "g~~.", "g~~j.", "cwX<Esc>.", "cwX<Esc>w.", "cwX<Esc>j.", "ct X<Esc>.", "cfoX<Esc>.", "ce<Esc>w.", "c$X<Esc>j.", "C!<Esc>j.", "C!<Esc>j0.", "cc!<Esc>j.", "S!<Esc>j.", "s!<Esc>l.", "x.", "x..", "X.", "X..", "D.", "Dj.", "Dj0.", "d$j.", "dd.", "ddj.", "dwj.", "dej.", "dbj.", "d0j.", "d^j.", "dtfj.", "dfoj.", "dfo;.", "dfo,.", "d;.", "dgg.", "dG.", "dj.", "dk.", "dkj.", "dip.", "dap.", "diw.", "daw.", "diW.", "daW.", "di(.", "di\".", "dit.", "dis.", "das.", "dl.", "dh.", "d}.", "d{.", "d).", "d(.", "d%.", "d/foo<CR>.", "d?foo<CR>.", "dn.", "dN.", "yyp.", "yyP.", "yyjp.", "ywp.", "yw$p.", "yw$P.", "\"ayy\"ap.", "\"ayyj\"ap.", "p.", "P.", "\"-p.", "xp.", "xp..", "ddp.", "ddP.", "ix<Esc>.", "ix<Esc>j.", "ax<Esc>.", "Ix<Esc>.", "Ax<Esc>.", "Ax<Esc>j.", "ox<Esc>.", "ox<Esc>j.", "Ox<Esc>.", "Ox<Esc>j.", "gIx<Esc>.", "ix<BS>y<Esc>.", "ix<C-w>y<Esc>.", "ix<C-u>y<Esc>.", "iab<Left>X<Esc>.", "iab<Left>X<Esc>j.", "i<C-r>0<Esc>.", "yyi<C-r>0<Esc>.", "yyA<C-r>0<Esc>j.", "&", "&.", ":s/o/0/<CR>j.", ":s/o/0/<CR>j&", ":s/o/0/<CR>j&.", ":s/o/0/g<CR>j&&", ":s/o/0/g<CR>jg&", "<C-a>.", "<C-x>.", "5<C-a>.", "<C-a>j.", "<C-a>2.", "<C-a>jj.", "vlx.", "vlxj.", "vlU.", "vlUj.", "vly.", "vlc!<Esc>.", "vlc!<Esc>j.", "vl>.", "vlr-.", "vlJ.", "Vx.", "Vd.", "Vdj.", "VjU.", "VjUj.", "Vj>.", "Vj>j.", "VjJ.", "VjJj.", "Vc!<Esc>.", "Vc!<Esc>j.", "<C-v>jx.", "<C-v>jxl.", "<C-v>jlx.", "<C-v>jld.", "<C-v>jc!<Esc>.", "<C-v>jc!<Esc>l.", "<C-v>jI!<Esc>.", "<C-v>jI!<Esc>l.", "<C-v>jA!<Esc>.", "<C-v>jA!<Esc>l.", "<C-v>j$A!<Esc>.", "<C-v>jr-.", "<C-v>jrx.", "<C-v>jU.", "<C-v>j>.", "<C-v>j<.", "<C-v>jJ."])
many("visual block more", "abcdef\nghijkl\nmnopqr\nstuvwx\nyz\n", ["<C-v>jj$A!<Esc>", "<C-v>jj$I!<Esc>", "<C-v>jjlA!<Esc>", "<C-v>jjlI!<Esc>", "l<C-v>jjlI!<Esc>", "l<C-v>jjlA!<Esc>", "l<C-v>jjlc!<Esc>", "l<C-v>jjlr!", "l<C-v>jjld", "l<C-v>jjly", "l<C-v>jjlyP", "l<C-v>jjlyp", "l<C-v>jjlyG$p", "l<C-v>jjlyGp", "l<C-v>jjlyGP", "l<C-v>jjlyjjjp", "l<C-v>jjlyl.", "l<C-v>jjlU", "l<C-v>jjlu", "l<C-v>jjl~", "l<C-v>jjl>", "l<C-v>jjl<", "l<C-v>jjlJ", "l<C-v>jjlo<Esc>x", "l<C-v>jjlO<Esc>x", "l<C-v>jjloy", "l<C-v>jjlOy", "l<C-v>jjloOy", "l<C-v>jjlooy", "l<C-v>jjl$y", "l<C-v>jjl$d", "l<C-v>jjl$c!<Esc>", "l<C-v>jjl<Esc>gvd", "l<C-v>jjl<Esc>`<x", "l<C-v>jjl<Esc>`>x", "l<C-v>jjl<Esc>gvA!<Esc>", "l<C-v>jjl<Esc>gvI!<Esc>", "l<C-v>jjlv", "l<C-v>jjlV", "l<C-v>jjlvd", "l<C-v>jjlVd", "l<C-v>jjl<C-v>", "l<C-v>jjl<C-v>d", "<C-v>3jd", "<C-v>3jlld", "<C-v>4jlld", "<C-v>5jd", "<C-v>G$d", "<C-v>Gd", "<C-v>Gld", "<C-v>Gx", "<C-v>GI!<Esc>", "<C-v>GA!<Esc>", "<C-v>G$A!<Esc>", "<C-v>jj$y$p", "<C-v>jj$yG$p", "<C-v>jjy$p", "<C-v>jjyjp", "<C-v>jjylp", "<C-v>jjyGp", "<C-v>jjyGP", "<C-v>jjyP", "<C-v>jjyp", "<C-v>jj\"ay\"aP", "<C-v>jj\"ay\"ap", "<C-v>jj\"ad\"ap", "<C-v>jjd\"1p", "<C-v>jjd\"-p", "<C-v>jjdp", "<C-v>jjdP", "<C-v>jjdGp", "<C-v>jjdG$p", "<C-v>jjd3p", "<C-v>jjy3p", "<C-v>jjy3P", "<C-v>jjy$3p", "<C-v>jjyl3p", "<C-v>jjyjj3P", "<C-v>jjyjjj3p", "<C-v>jjyvp", "<C-v>jjyVp", "<C-v>jjy<C-v>jp", "<C-v>jjyjvlp", "<C-v>jjyjvllp", "<C-v>jjyjVp", "<C-v>jjyj<C-v>p", "<C-v>jjyj<C-v>lp", "<C-v>jjyj<C-v>jp", "<C-v>jjyj<C-v>jlp", "<C-v>jjyj<C-v>jllp", "<C-v>jlyj<C-v>jjlp", "<C-v>jlyjj<C-v>jlp", "<C-v>jlyG<C-v>klp", "<C-v>jlyGlP", "<C-v>jlyGllp", "<C-v>jlyG$p", "<C-v>jlyG$P", "<C-v>jlyGllllp", "<C-v>jlyGllllllllp", "<C-v>jlyG$llllp", "<C-v>jlyGh3p", "<C-v>jlyG3P"])
many("text objects more", "say 'hi there' and `code here` (a (b) c) \"q r\" <x y>\nnext line\n", ["di'", "da'", "ci'X<Esc>", "yi'P", "vi'd", "va'd", "di`", "da`", "ci`X<Esc>", "vi`d", "va`d", "fhdi'", "fhda'", "fhdi`", "fcdi`", "fcda`", "fcdi'", "f(di(", "f(da(", "f(di)", "fbdi(", "fbda(", "fbd2i(", "fbd2a(", "fbvi(", "fbvi(i(", "fbva(a(", "fbvi(a(d", "fbva(i(d", "fqdi\"", "fqda\"", "fqci\"X<Esc>", "f<di<", "f<da<", "f<di>", "fxdi<", "fxda>", "fxdit", "di[", "di{", "diB", "dib", "diW", "daW", "diw", "daw", "d2iw", "d2aw", "d3aw", "d2iW", "d2aW", "wdiw", "wdaw", "wwdiw", "wwdaw", "wwwdiw", "wwwdaw", "$diw", "$daw", "$diW", "$daW", "ldiw.", "ldaw.", "jdip", "jdap", "jd2ap", "jd2ip", "jdip.", "vipd", "vapd", "vip<Esc>x", "vipip<Esc>x", "vapap<Esc>x", "vipapd", "viwiwd", "viwiwiwd", "vawawd", "vawiwd", "viwawd", "viwaw<Esc>x", "viwiwiw<Esc>x", "fhvi'd", "fhvi'i'd", "fhva'a'd", "fhvi'a'd", "fhva'i'd", "fhv2i'd", "fhv2a'd", "fhvi'<Esc>x", "ffvi\"<Esc>x", "fqvi\"d", "fqva\"d", "fqvi\"i\"d", "fqva\"a\"d"])
many("misc normal", "  alpha beta\n  gamma delta\n\nzeta\n", ["gi", "gix<Esc>", "ix<Esc>jgix<Esc>", "ix<Esc>jgIx<Esc>", "gIx<Esc>", "jgIx<Esc>", "jgJ", "jJ", "jjJ", "Gk", "ga", "g8", "g<C-g>", "go", "gp", "gP", "gv", "gvd", "g&", "g~w", "g~~", "gUl", "gUU", "guU", "g??", "==", "=j", "=ip", "=G", "gg=G", "j=", "3==", "gg=2j", "ZZ", "ZQ", "zz", "zt", "zb", "z.", "z<CR>", "z-", "zh", "zl", "zH", "zL", "zs", "ze", "xp", "ddp", "dwwP", "ylp", "yl2p", "ylP", "~", "~~", "3~", "20~", "$~", "$~~", "g~l", "r<Esc>", "ra", "2ra", "9ra", "$ra", "$2ra", "Rx<Esc>", "R<Esc>", "Rxyz<BS><BS><Esc>", "Rxyz<BS><BS><BS><Esc>", "Rxyz<BS><BS><BS><BS><Esc>", "jRx<CR>y<Esc>", "Rx<CR>y<Esc>", "2Rx<Esc>", "3Rxy<Esc>", "Rx<Left>y<Esc>", "Rxy<Left><Left>z<Esc>", "Rx<Home>y<Esc>", "A<Home>x<Esc>", "A<End>x<Esc>", "i<Del>x<Esc>", "A<Del>x<Esc>", "jI<BS>x<Esc>", "jA<BS>x<Esc>", "ix<Up>y<Esc>", "jix<Up>y<Esc>", "jix<Down>y<Esc>", "ix<PageDown>y<Esc>", "i<C-d>x<Esc>", "i<C-t>x<Esc>", "A<C-t>x<Esc>", "A<C-d>x<Esc>", "A<C-t><C-t>x<Esc>", "A<C-t><C-d>x<Esc>", "jA<C-d>x<Esc>", "jA<C-t>x<Esc>", "ox<C-d>y<Esc>", "ox<C-t>y<Esc>", "oy<C-w>x<Esc>", "oy z<C-w>x<Esc>", "oy z<C-w><C-w>x<Esc>", "oy z<C-u>x<Esc>", "oy<CR>z<C-u>x<Esc>", "oy<CR>z<BS><BS>x<Esc>", "oy<CR>z<BS><BS><BS>x<Esc>", "i<C-v>u00e9<Esc>", "i<C-v><Tab>x<Esc>", "i<C-q>065<Esc>", "ia<C-o>xb<Esc>", "ia<C-o>0b<Esc>", "ia<C-o>$b<Esc>", "ia<C-o>dd", "ia<C-o>ddb<Esc>", "A<C-o>0x<Esc>", "A<C-a>x<Esc>", "ixy<Esc>A<C-a><Esc>", "ixy<Esc>jA<C-a><Esc>", "jA<C-y>x<Esc>", "jA<C-e>x<Esc>", "jjA<C-y>x<Esc>", "jjjA<C-y>x<Esc>", "jjjA<C-e>x<Esc>", "ix<C-n>y<Esc>", "ix<C-p>y<Esc>", "ia<Esc>u", "ia<Esc>uu", "ia<Esc>u<C-r>", "ia<Esc>U", "xxU", "xxUU", "xjxU", "xjxkU", "xjxkUU", ])
many("ex misc", "  alpha beta\n  gamma delta\n\nzeta\n", [":2<CR>x", ":2;3d<CR>", ":.;+1d<CR>", ":$<CR>x", ":%<CR>", ":1,2<CR>x", ":+<CR>x", ":-<CR>x", ":3<CR>:-<CR>x", ":1<CR>:+2<CR>x", ":/zeta/<CR>x", ":?alpha?<CR>x", "G:?gamma?<CR>x", ":/alpha/;/gamma/<CR>x", ":'<<CR>x", "Vj<Esc>:'<<CR>x", "Vj<Esc>:'><CR>x", "ma:'a<CR>x", "jmaG:'a<CR>x", ":normal! xx<CR>", ":undo<CR>", "x:undo<CR>", "x:undo<CR>:redo<CR>", "x<U>x<U>:undo<CR>", "x<U>x<U>:undo 0<CR>", "x<U>x<U>:undo 1<CR>", "x<U>x<U>:earlier 1<CR>", "x<U>x<U>u:later 1<CR>", "x<U>:redo<CR>", "x<U>u:redo<CR>", ":2d<CR>:undo<CR>", ":2d<CR>u", ":2d<CR>u<C-r>", ":d<CR>.", ":d<CR>j.", ":s/a/b/<CR>.", ":s/a/b/<CR>j.", ":s/a/b/<CR>j&", ":s/a/b/g<CR>j&", ":s/a/b/g<CR>j:&&<CR>", ":s/a/b/g<CR>j:&<CR>", ":s/a/b/<CR>jj@:", ":noh<CR>", ":nohlsearch<CR>x", ":echo 1<CR>x", ":let x=1<CR>x", ":map a b<CR>x", ":marks<CR>x", ":reg<CR>x", ":jumps<CR>x", ":changes<CR>x", ":ls<CR>x", ":file<CR>x", ":pwd<CR>x", ":p<CR>x", ":nu<CR>x", ":2nu<CR>x", ":wincmd j<CR>x", ":only<CR>x", ":startinsert<CR>x<Esc>", ":stopinsert<CR>x", ":center<CR>", ":2center 10<CR>", ":2,3center 20<CR>", ":right 20<CR>", ":2,3right 20<CR>", ":left<CR>", ":2,3left 4<CR>", ":%left<CR>", ":left 0<CR>", ":2,3le<CR>", ":ri<CR>", ":ce<CR>"])

def vim_notation(keys):
    out = []
    i = 0
    while i < len(keys):
        if keys[i] == '<':
            j = keys.find('>', i)
            if j != -1 and re.fullmatch(r"<[A-Za-z\-]+>", keys[i:j + 1]):
                out.append("\\" + keys[i:j + 1])
                i = j + 1
                continue
        c = keys[i]
        out.append({'"': '\\"', "\\": "\\\\"}.get(c, c))
        i += 1
    return "".join(out)

def run_vim(text, keys, start, regs=None, files=None):
    with tempfile.TemporaryDirectory() as d:
        src = os.path.join(d, "in.txt")
        out = os.path.join(d, "out.txt")
        info = os.path.join(d, "info.txt")
        work = os.path.join(d, "w")
        os.mkdir(work)
        for fname, body in (files or {}).items():
            open(os.path.join(work, fname), "w").write(body)
        open(src, "w").write(text)
        script = os.path.join(d, "run.vim")
        normal = vim_notation(keys)
        open(script, "w").write(
            f'set nocompatible noswapfile nobackup viminfo= sw=4 ts=4 et ai nohlsearch nowrapscan\n'.replace("nowrapscan", "wrapscan") +
            f'cd {work}\n' +
            f'clearjumps\n' +
            f'call cursor({start[0]}, {start[1]})\n' +
            ''.join(f'call setreg({json.dumps(n)}, {json.dumps(v)}, "c")\n' for n, v in (regs or {}).items()) +
            f'let g:err = ""\n'
            f'try\n' +
            "".join(f'  silent! exe "normal {vim_notation(chunk)}"\n  let &ul = &ul\n' for chunk in keys.split("<U>")) +
            f'catch\n'
            f'  let g:err = v:exception\n'
            f'endtry\n'
            f'if mode() != "n" | exe "normal! \\<Esc>" | endif\n'
            f'let g:cur = [line("."), col(".")]\n'
            f'let g:reg = getreg(\'"\')\n'
            f'call writefile([json_encode({{"cursor": g:cur, "reg": g:reg, "err": g:err}})], "{info}")\n'
            f'silent write! {out}\n'
            f'qall!\n'
        )
        try:
          subprocess.run(["vim", "-es", "-u", "NONE", "-N", "-i", "NONE", src, "-S", script], timeout=20,
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        except subprocess.TimeoutExpired:
          return None
        try:
            res = json.load(open(info))
            res["text"] = open(out).read()
            res["files"] = {f: open(os.path.join(work, f)).read() for f in sorted(os.listdir(work))}
        except Exception as e:
            return None
        return res

def main():
    """GEN_FULL=1 re-records every case; otherwise cases already in corpus.json are kept."""
    from concurrent.futures import ThreadPoolExecutor
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "corpus.json")
    old = {}
    if os.path.exists(path) and not os.environ.get("GEN_FULL"):
        for c in json.load(open(path)):
            old[case_key(c["text"], c["keys"], c["start"], c["regs"], c.get("files_in", {}))] = c
    seen = set()
    todo = []
    for name, text, keys, start, *rest in CASES:
        regs = rest[0] if rest else {}
        files = rest[1] if len(rest) > 1 else {}
        key = case_key(text, keys, start, regs, files)
        if key in seen:
            continue
        seen.add(key)
        todo.append((name, text, keys, start, regs, files, key))

    def record(item):
        name, text, keys, start, regs, files, key = item
        if key in old:
            return {**old[key], "name": name}
        res = run_vim(text, keys, start, regs, files)
        if res is None:
            print("vim failed:", name, file=sys.stderr)
            return None
        out = {"name": name, "text": text, "keys": keys, "start": list(start),
               "regs": regs, "text_out": res["text"], "cursor_out": res["cursor"], "reg_out": res["reg"], "err": res["err"]}
        if files:
            out["files_in"] = files
        if files or res["files"]:
            out["files_out"] = res["files"]
        return out

    with ThreadPoolExecutor(max_workers=8) as pool:
        cases = [c for c in pool.map(record, todo) if c is not None]
    json.dump(cases, open(path, "w"), indent=0, ensure_ascii=False)
    print(len(cases), "cases ->", path)

def case_key(text, keys, start, regs, files):
    return json.dumps([text, keys, list(start), regs, files], sort_keys=True)

main()
