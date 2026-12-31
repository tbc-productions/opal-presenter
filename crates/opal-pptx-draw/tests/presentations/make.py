"""Writes Opal's test presentations: small .pptx files, one per feature.

Run as `python3 make.py .` in this folder after changing it, then look at
what the reference pictures become (see `tests/presentations.rs`).
"""
import struct, sys, zipfile, zlib

NS = ('xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
      'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"')
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
W, H = 12192000, 6858000


def png(width, height):
    """A picture with four coloured quarters and a white cross, so crops and turns show."""
    rows = b""
    for y in range(height):
        row = b"\x00"
        for x in range(width):
            left, top = x < width // 2, y < height // 2
            if abs(x - width // 2) < 3 or abs(y - height // 2) < 3:
                c = (255, 255, 255)
            elif left and top:
                c = (214, 69, 65)
            elif top:
                c = (38, 166, 91)
            elif left:
                c = (65, 131, 215)
            else:
                c = (244, 179, 80)
            row += bytes(c)
        rows += row

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))


def rels(items):
    kind = lambda k: k if k.startswith("http") else f"{REL}/{k}"
    outside = lambda t: ' TargetMode="External"' if t.startswith(("file:", "https:")) else ""
    body = "".join(f'<Relationship Id="{i}" Type="{kind(k)}" Target="{t}"{outside(t)}/>' for i, k, t in items)
    return HEAD + f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{body}</Relationships>'


THEME = HEAD + f'''<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Opal test"><a:themeElements>
<a:clrScheme name="Opal test"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
<a:dk2><a:srgbClr val="1F2A44"/></a:dk2><a:lt2><a:srgbClr val="EEF1F6"/></a:lt2>
<a:accent1><a:srgbClr val="2F6FDE"/></a:accent1><a:accent2><a:srgbClr val="E0663A"/></a:accent2><a:accent3><a:srgbClr val="3BA676"/></a:accent3>
<a:accent4><a:srgbClr val="F2B134"/></a:accent4><a:accent5><a:srgbClr val="8A5BD6"/></a:accent5><a:accent6><a:srgbClr val="2BB3C0"/></a:accent6>
<a:hlink><a:srgbClr val="2F6FDE"/></a:hlink><a:folHlink><a:srgbClr val="8A5BD6"/></a:folHlink></a:clrScheme>
<a:fontScheme name="Opal test"><a:majorFont><a:latin typeface="Source Serif 4"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont>
<a:minorFont><a:latin typeface="Inter"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme>
<a:fmtScheme name="Opal test"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst>
<a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>
<a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>
<a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme>
</a:themeElements></a:theme>'''


def ph(kind, idx, name, pid, xfrm="", body=""):
    kind_attr = f' type="{kind}"' if kind else ""
    idx_attr = f' idx="{idx}"' if idx is not None else ""
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{pid}" name="{name}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr>'
            f'<p:nvPr><p:ph{kind_attr}{idx_attr}/></p:nvPr></p:nvSpPr><p:spPr>{xfrm}</p:spPr>{body}</p:sp>')


def xfrm(x, y, cx, cy, rot=0, flip=""):
    r = f' rot="{rot}"' if rot else ""
    return f'<a:xfrm{r}{flip}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>'


TREE = ('<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>'
        '<p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>')


def levels(first_size, marks=True):
    out = ""
    for n in range(1, 4):
        indent = 342900 if n == 1 else 285750
        left = 342900 + 457200 * (n - 1) if marks else 0
        mark = f'<a:buFont typeface="Inter"/><a:buChar char="{"•–•"[n - 1]}"/>' if marks else "<a:buNone/>"
        hang = f' indent="-{indent}"' if marks else ""
        out += (f'<a:lvl{n}pPr marL="{left}"{hang} algn="l"><a:spcBef><a:spcPts val="{1000 if marks else 0}"/></a:spcBef>{mark}'
                f'<a:defRPr sz="{first_size - 400 * (n - 1)}"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill>'
                f'<a:latin typeface="+mn-lt"/></a:defRPr></a:lvl{n}pPr>')
    return out


MASTER = HEAD + f'''<p:sldMaster {NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>{TREE}
{ph("title", None, "Title", 2, xfrm(838200, 365125, 10515600, 1325563), '<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-AU"/><a:t>Title</a:t></a:r></a:p></p:txBody>')}
{ph("body", 1, "Body", 3, xfrm(838200, 1825625, 10515600, 4351338), '<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-AU"/><a:t>Text</a:t></a:r></a:p></p:txBody>')}
{ph("sldNum", 4, "Slide number", 4, xfrm(9448800, 6356350, 1905000, 365125), '<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle><a:lvl1pPr algn="r"><a:defRPr sz="1200"><a:solidFill><a:schemeClr val="tx1"><a:tint val="60000"/></a:schemeClr></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle><a:p><a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}" type="slidenum"><a:rPr lang="en-AU"/><a:t>#</a:t></a:fld><a:endParaRPr lang="en-AU"/></a:p></p:txBody>')}
<p:sp><p:nvSpPr><p:cNvPr id="5" name="Master bar"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{xfrm(0, 6705600, W, 152400)}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>
</p:spTree></p:cSld>
<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/><p:sldLayoutId id="2147483650" r:id="rId2"/><p:sldLayoutId id="2147483651" r:id="rId3"/></p:sldLayoutIdLst>
<p:txStyles><p:titleStyle><a:lvl1pPr algn="l"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:buNone/><a:defRPr sz="4400"><a:solidFill><a:schemeClr val="tx2"/></a:solidFill><a:latin typeface="+mj-lt"/></a:defRPr></a:lvl1pPr></p:titleStyle>
<p:bodyStyle>{levels(2800)}</p:bodyStyle>
<p:otherStyle><a:lvl1pPr marL="0" algn="l"><a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/></a:defRPr></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>'''

EMPTY = '<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-AU"/></a:p></p:txBody>'


def layout(name, kind, shapes):
    return HEAD + (f'<p:sldLayout {NS} type="{kind}" preserve="1"><p:cSld name="{name}"><p:spTree>{TREE}{shapes}</p:spTree></p:cSld>'
                   '<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>')


LAYOUTS = [
    layout("Title slide", "title",
           ph("ctrTitle", None, "Title", 2, xfrm(1524000, 1122363, 9144000, 2387600),
              '<p:txBody><a:bodyPr anchor="b"/><a:lstStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="6000"/></a:lvl1pPr></a:lstStyle><a:p><a:endParaRPr lang="en-AU"/></a:p></p:txBody>')
           + ph("subTitle", 1, "Subtitle", 3, xfrm(1524000, 3602038, 9144000, 1655762),
                '<p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr marL="0" indent="0" algn="ctr"><a:buNone/><a:defRPr sz="2400"/></a:lvl1pPr></a:lstStyle><a:p><a:endParaRPr lang="en-AU"/></a:p></p:txBody>')),
    layout("Title and content", "obj",
           ph("title", None, "Title", 2, "", EMPTY) + ph(None, 1, "Content", 3, "", EMPTY)
           + ph("sldNum", 12, "Slide number", 4, "", '<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="slidenum"><a:rPr lang="en-AU"/><a:t>#</a:t></a:fld><a:endParaRPr lang="en-AU"/></a:p></p:txBody>')),
    layout("Title only", "titleOnly", ph("title", None, "Title", 2, "", EMPTY)),
]


def slide(shapes, background="", after=""):
    return HEAD + (f'<p:sld {NS}><p:cSld>{background}<p:spTree>{TREE}{shapes}</p:spTree></p:cSld>'
                   f'<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{after}</p:sld>')


def run(text, props=""):
    return f'<a:r><a:rPr lang="en-AU"{props}/><a:t>{text}</a:t></a:r>' if ">" not in props else f'<a:r><a:rPr lang="en-AU"{props}</a:rPr><a:t>{text}</a:t></a:r>'


def para(text, ppr="", props=""):
    return f'<a:p>{ppr}{run(text, props)}</a:p>'


def title(text):
    return ph("title", None, "Title", 2, "", f'<p:txBody><a:bodyPr/><a:lstStyle/>{para(text)}</p:txBody>')


def number():
    return ph("sldNum", 12, "Slide number", 9, "", '<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="slidenum"><a:rPr lang="en-AU"/><a:t>0</a:t></a:fld><a:endParaRPr lang="en-AU"/></a:p></p:txBody>')


def solid(colour, extra=""):
    if len(colour) == 6 and all(c in "0123456789ABCDEF" for c in colour):
        return f'<a:solidFill><a:srgbClr val="{colour}">{extra}</a:srgbClr></a:solidFill>'
    return f'<a:solidFill><a:schemeClr val="{colour}">{extra}</a:schemeClr></a:solidFill>'


def shape(pid, name, preset, frame, fill="", line="", text="", adjust="", geometry=None, style=""):
    geom = geometry or f'<a:prstGeom prst="{preset}"><a:avLst>{adjust}</a:avLst></a:prstGeom>'
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{pid}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>'
            f'<p:spPr>{frame}{geom}{fill}{line}</p:spPr>{style}{text}</p:sp>')


def box(pid, frame, paragraphs, body='wrap="square"', fill="<a:noFill/>", line=""):
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{pid}" name="Text {pid}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>'
            f'<p:spPr>{frame}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{fill}{line}</p:spPr>'
            f'<p:txBody><a:bodyPr {body}/><a:lstStyle/>{paragraphs}</p:txBody></p:sp>')


def pic(pid, rid, frame, crop="", geometry="rect"):
    return (f'<p:pic><p:nvPicPr><p:cNvPr id="{pid}" name="Picture {pid}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>'
            f'<p:blipFill><a:blip r:embed="{rid}"/>{crop}<a:stretch><a:fillRect/></a:stretch></p:blipFill>'
            f'<p:spPr>{frame}<a:prstGeom prst="{geometry}"><a:avLst/></a:prstGeom></p:spPr></p:pic>')


def ln(colour, width=19050):
    return f'<a:ln w="{width}">{solid(colour)}</a:ln>'


def text():
    one = slide(
        ph("ctrTitle", None, "Title", 2, "", f'<p:txBody><a:bodyPr/><a:lstStyle/>{para("Opal draws this itself")}</p:txBody>')
        + ph("subTitle", 1, "Subtitle", 3, "", f'<p:txBody><a:bodyPr/><a:lstStyle/>{para("Text from the theme, its master and its layout")}{para("A second line, in the theme’s body font")}</p:txBody>'))
    body = (para("The first level, with a bullet from the master")
            + f'<a:p><a:pPr lvl="1"/>{run("A second level with ")}{run("bold", " b=\"1\"")}{run(", ")}{run("italic", " i=\"1\"")}{run(" and ")}{run("underlined", " u=\"sng\"")}{run(" words")}</a:p>'
            + f'<a:p><a:pPr lvl="2"/>{run("A third level in ")}{run("an accent colour", ">" + solid("accent2"))}{run(" and a ")}{run("lighter tint", ">" + solid("accent1", "<a:lumMod val=\"60000\"/><a:lumOff val=\"40000\"/>"))}</a:p>'
            + para("A long first-level line that has to wrap onto a second line of the box, so the hanging indent shows under the bullet")
            + f'<a:p><a:pPr marL="457200" indent="-457200"><a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/></a:pPr>{run("Numbered, one")}</a:p>'
            + f'<a:p><a:pPr marL="457200" indent="-457200"><a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/></a:pPr>{run("Numbered, two")}</a:p>'
            + f'<a:p><a:pPr marL="457200" indent="-457200" algn="ctr"><a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/></a:pPr>{run("Centred and bold, with its number", " b=\"1\"")}</a:p>'
            + f'<a:p><a:pPr marL="0" indent="0"><a:buNone/></a:pPr>{run("No bullet, in a serif", ">" + "<a:latin typeface=\"Source Serif 4\"/>")}</a:p>')
    two = slide(title("Bullets, levels and runs") + ph(None, 1, "Content", 3, "", f'<p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody>') + number())
    edge = ln("tx2", 12700)
    boxes = ""
    for n, (anchor, align) in enumerate([("t", "l"), ("ctr", "ctr"), ("b", "r")]):
        boxes += box(10 + n, xfrm(838200 + n * 3581400, 1825625, 3352800, 1600200),
                     f'<a:p><a:pPr algn="{align}"/>{run(["Top left", "Middle centre", "Bottom right"][n])}</a:p><a:p><a:pPr algn="{align}"/>{run("second line")}</a:p>',
                     f'wrap="square" anchor="{anchor}"', line=edge)
    boxes += box(20, xfrm(838200, 3657600, 3352800, 1600200),
                 para("Shrunk to fit by the app that saved it, with tighter lines, so all of this stays inside its box"),
                 'wrap="square"><a:normAutofit fontScale="62500" lnSpcReduction="20000"/></a:bodyPr><a:bodyPr', line=edge).replace('/></a:bodyPr><a:bodyPr/>', '/></a:bodyPr>')
    boxes += box(21, xfrm(4419600, 3657600, 3352800, 1600200),
                 f'<a:p>{run("Wide insets,")}<a:br><a:rPr lang="en-AU"/></a:br>{run("a line break")}</a:p><a:p><a:endParaRPr lang="en-AU" sz="1000"/></a:p>{para("and an empty line above")}',
                 'wrap="square" lIns="457200" tIns="228600" rIns="457200" bIns="228600"', fill=solid("bg2"), line=edge)
    boxes += box(22, xfrm(8001000, 3657600, 3352800, 1600200),
                 f'<a:p><a:pPr algn="ctr"/>{run("Not wrapped: this runs past both edges of its box", " sz=\"1600\"")}</a:p>',
                 'wrap="none" anchor="ctr"', line=edge)
    boxes += box(23, xfrm(838200, 5410200, 10515600, 914400),
                 f'<a:p><a:pPr algn="just"><a:lnSpc><a:spcPct val="150000"/></a:lnSpc></a:pPr>{run("Justified, with lines one and a half times as far apart as usual, across the whole width of the slide so that it takes two lines to say and both edges line up.", " sz=\"1400\"")}</a:p>')
    three = slide(title("Boxes, anchors and alignment") + boxes)
    marks = (f'<a:p>{run("Water is H")}{run("2", " baseline=\"-25000\"")}{run("O, and E = mc")}{run("2", " baseline=\"30000\"")}</a:p>'
             + f'<a:p>{run("Was ")}{run("$20", " strike=\"sngStrike\"")}{run(", now $15, on the 1")}{run("st", " baseline=\"30000\"")}{run(" of May")}</a:p>'
             + f'<a:p>{run("Struck and underlined", " strike=\"dblStrike\" u=\"sng\"")}{run(" beside plain words")}</a:p>')
    turned = (box(11, xfrm(838200, 3429000, 1371600, 2743200), para("Reads down the shape, wrapped in it"), 'wrap="square" vert="vert"', line=edge)
              + box(12, xfrm(2667000, 3429000, 1371600, 2743200), para("Reads up the shape, at its far side"), 'wrap="square" vert="vert270" anchor="b"', line=edge)
              + box(13, xfrm(4495800, 3429000, 2743200, 1371600), para("Across, as usual"), 'wrap="square" anchor="ctr"', line=edge))
    four = slide(title("Struck, raised, lowered and turned") + box(10, xfrm(838200, 1825625, 10515600, 1371600), marks, 'wrap="square"') + turned)
    stops = '<a:pPr><a:tabLst><a:tab pos="2743200" algn="l"/><a:tab pos="5486400" algn="ctr"/><a:tab pos="8229600" algn="r"/></a:tabLst></a:pPr>'
    tabbed = (para("Item\tLeft\tCentre\tRight", stops, ' b="1"') + para("Bread\tSourdough\tTwo loaves\t$14.00", stops)
              + para("Milk\tFull cream\tSix\t$9.60", stops) + para("One\ttab\tan inch\tapart"))
    five = slide(title("Tab stops") + box(10, xfrm(838200, 1825625, 10515600, 2743200), tabbed, 'wrap="square"', line=edge)
                 + shape(11, "Left stop", "line", xfrm(3672840, 1600200, 0, 3200400), "", ln("accent1", 6350))
                 + shape(12, "Centre stop", "line", xfrm(6416040, 1600200, 0, 3200400), "", ln("accent1", 6350))
                 + shape(13, "Right stop", "line", xfrm(9159240, 1600200, 0, 3200400), "", ln("accent1", 6350)))
    yellow = '><a:highlight><a:srgbClr val="FFE066"/></a:highlight>'
    spaced = (para("A third of an inch below this paragraph", '<a:pPr><a:spcAft><a:spcPts val="2400"/></a:spcAft></a:pPr>')
              + para("Lines set exactly thirty points apart, in a paragraph long enough to wrap on to a second line so that the height shows between them",
                     '<a:pPr><a:lnSpc><a:spcPts val="3000"/></a:lnSpc><a:spcAft><a:spcPct val="50000"/></a:spcAft></a:pPr>')
              + f'<a:p>{run("Shown in capitals, ", ' cap="all"')}{run("in Small Capitals, ", ' cap="small"')}{run("and as typed")}</a:p>'
              + f'<a:p>{run("Letters spaced out, ", ' spc="600"')}{run("letters drawn tighter, ", ' spc="-150"')}{run("and as usual")}</a:p>'
              + f'<a:p>{run("Some words ")}{run("highlighted in yellow", yellow)}{run(" in a line of text")}</a:p>')
    six = slide(title("Spacing, capitals and highlight") + box(10, xfrm(838200, 1825625, 10515600, 3657600), spaced, 'wrap="square"', line=edge))
    lined = lambda colour, width: f'<a:ln w="{width}">{solid(colour)}</a:ln>'
    blend = ('<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="D7263D"/></a:gs><a:gs pos="100000"><a:srgbClr val="F2B134"/></a:gs></a:gsLst>'
             '<a:lin ang="5400000" scaled="0"/></a:gradFill>')
    outlined = (f'<a:p>{run("White with a dark line", ' sz="5400" b="1">' + lined("1F2A44", 19050) + solid("FFFFFF"))}</a:p>'
                + f'<a:p>{run("Hollow letters", ' sz="5400" b="1">' + lined("D7263D", 25400) + "<a:noFill/>")}</a:p>'
                + f'<a:p>{run("A blend runs down the letters, ", ' sz="2800">' + blend)}{run("and a line can be underlined", ' sz="2800" u="sng">' + lined("2E6FDE", 9525) + solid("F2B134"))}</a:p>')
    across = ('<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="2E6FDE"/></a:gs><a:gs pos="50000"><a:srgbClr val="7B2CBF"/></a:gs>'
              '<a:gs pos="100000"><a:srgbClr val="D7263D"/></a:gs></a:gsLst><a:lin ang="0" scaled="0"/></a:gradFill>')
    outlined += f'<a:p>{run("One blend across ", ' sz="4000" b="1">' + across)}{run("two runs", ' sz="4000" b="1" i="1">' + across)}</a:p>'
    seven = slide(title("Outlined letters") + box(10, xfrm(838200, 1825625, 10515600, 3657600), outlined, 'wrap="square"', fill=solid("bg2")))
    def art(pid, frame, warp, words, props, adjust=""):
        return (f'<p:sp><p:nvSpPr><p:cNvPr id="{pid}" name="WordArt {pid}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>'
                f'<p:spPr>{frame}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{ln("tx2", 6350)}</p:spPr>'
                f'<p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" fromWordArt="1"><a:prstTxWarp prst="{warp}"><a:avLst>{adjust}</a:avLst></a:prstTxWarp></a:bodyPr>'
                f'<a:lstStyle/>{"".join(para(line, '<a:pPr algn="ctr"/>', props) for line in words)}</p:txBody></p:sp>')
    hollow = ' sz="1800" b="1">' + lined("1F2A44", 12700) + "<a:noFill/>"
    filled = lambda colour: ' sz="1800" b="1">' + solid(colour)
    bent = (art(10, xfrm(838200, 1752600, 4800600, 1371600), "textFadeUp", ["Narrower towards the top"], hollow)
            + art(11, xfrm(6400800, 1752600, 4800600, 1371600), "textSlantUp", ["Climbing to the right"],
                  filled("D7263D") + '<a:effectLst><a:outerShdw blurRad="38100" dist="38100" dir="2700000" algn="tl"><a:srgbClr val="000000"><a:alpha val="45000"/></a:srgbClr></a:outerShdw></a:effectLst>')
            + art(12, xfrm(838200, 3505200, 3200400, 1371600), "textTriangle", ["Two lines that", "come to a point"], filled("2E6FDE"))
            + art(13, xfrm(4419600, 3505200, 3200400, 1371600), "textChevronInverted", ["Bent in the middle"], filled("1F2A44"), '<a:gd name="adj" fmla="val 60000"/>')
            + art(14, xfrm(8001000, 3505200, 3200400, 1371600), "textFadeRight", ["Shorter at the end"], hollow)
            + art(15, xfrm(838200, 5257800, 3200400, 685800), "textPlain", ["Stretched to fit"], filled("F2B134")))
    eight = slide(title("Bent words") + bent)
    curved = (art(10, xfrm(838200, 1676400, 2438400, 1066800), "textInflate", ["Swelling in the middle"], filled("2E6FDE"))
              + art(11, xfrm(3505200, 1676400, 2438400, 1066800), "textDeflate", ["Pinched in the middle"], filled("1F2A44"))
              + art(12, xfrm(6172200, 1676400, 2438400, 1066800), "textWave1", ["One wave, rising first"], filled("D7263D"))
              + art(13, xfrm(8839200, 1676400, 2438400, 1066800), "textDoubleWave1", ["Two waves along"], hollow)
              + art(14, xfrm(838200, 2971800, 2438400, 1066800), "textCanUp", ["Round a can"], filled("7B2CBF"))
              + art(15, xfrm(3505200, 2971800, 2438400, 1066800), "textCurveUp", ["Curving upwards"], filled("2E6FDE"))
              + art(16, xfrm(6172200, 2971800, 2438400, 1066800), "textStop", ["Stop"], filled("D7263D"))
              + art(17, xfrm(8839200, 2971800, 2438400, 1066800), "textDeflateBottom", ["Pinched below"], hollow)
              + art(18, xfrm(838200, 4267200, 2133600, 2133600), "textArchUp", ["Over the top"], filled("1F2A44"))
              + art(19, xfrm(3505200, 4267200, 2133600, 2133600), "textArchDown", ["Along the bottom"], filled("2E6FDE"))
              + art(20, xfrm(6172200, 4267200, 2133600, 2133600), "textCircle", ["All the way round a ring, once "], filled("D7263D"))
              + art(21, xfrm(8839200, 4267200, 2133600, 2133600), "textArchUpPour", ["Filling the top"], filled("7B2CBF")))
    nine = slide(title("Curved words") + curved)
    banded = (art(10, xfrm(838200, 1752600, 4800600, 1371600), "textCascadeUp", ["Climbing, a little smaller"], filled("2E6FDE"))
              + art(11, xfrm(6400800, 1752600, 4800600, 1371600), "textCascadeDown", ["Falling, a little larger"], filled("D7263D"))
              + art(12, xfrm(838200, 3505200, 4800600, 2286000), "textDeflateInflate", ["Pinched above", "and swollen below"], filled("1F2A44"))
              + art(13, xfrm(6400800, 3505200, 4800600, 2286000), "textDeflateInflateDeflate", ["Pinched above,", "swollen between", "and pinched below"], hollow))
    ten = slide(title("Words in bands") + banded)
    button = ["Over the top", "across", "and underneath"]
    hoop = ["Round the far side and back along the near "]
    ringed = (art(10, xfrm(838200, 1752600, 3200400, 3200400), "textButton", button, filled("1F2A44"))
              + art(11, xfrm(4495800, 1752600, 3200400, 3200400), "textButtonPour", button, filled("2E6FDE"))
              + art(12, xfrm(8153400, 1752600, 3200400, 1447800), "textRingInside", hoop, filled("D7263D"))
              + art(13, xfrm(8153400, 3505200, 3200400, 1447800), "textRingOutside", hoop, hollow))
    eleven = slide(title("Buttons and hoops") + ringed)
    return [(one, 0, []), (two, 1, []), (three, 2, []), (four, 2, []), (five, 2, []), (six, 2, []), (seven, 2, []), (eight, 2, []), (nine, 2, []), (ten, 2, []), (eleven, 2, [])]


def shapes():
    names = ["rect", "roundRect", "ellipse", "triangle", "rtTriangle", "diamond", "parallelogram", "trapezoid",
             "hexagon", "octagon", "pentagon", "star5", "rightArrow", "leftArrow", "upArrow", "downArrow",
             "chevron", "homePlate", "plus", "frame", "donut", "round2SameRect", "star4", "star8"]
    grid = ""
    for n, name in enumerate(names):
        col, row = n % 8, n // 8
        accent = f"accent{n % 6 + 1}"
        grid += shape(10 + n, name, name, xfrm(838200 + col * 1333500, 1752600 + row * 1447800, 1066800, 1066800 if name not in ("rightArrow", "leftArrow", "chevron", "homePlate", "parallelogram") else 762000),
                      solid(accent), ln("tx2"))
    one = slide(title("The preset shapes") + grid)
    custom = ('<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="200" h="100">'
              '<a:moveTo><a:pt x="0" y="100"/></a:moveTo><a:cubicBezTo><a:pt x="50" y="-40"/><a:pt x="150" y="-40"/><a:pt x="200" y="100"/></a:cubicBezTo>'
              '<a:quadBezTo><a:pt x="100" y="40"/><a:pt x="0" y="100"/></a:quadBezTo><a:close/></a:path></a:pathLst></a:custGeom>')
    arc = ('<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="100" h="100" fill="none">'
           '<a:moveTo><a:pt x="0" y="50"/></a:moveTo><a:arcTo wR="50" hR="50" stAng="10800000" swAng="16200000"/></a:path></a:pathLst></a:custGeom>')
    grad = lambda ang: (f'<a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="accent1"/></a:gs><a:gs pos="50000"><a:schemeClr val="accent5"/></a:gs>'
                        f'<a:gs pos="100000"><a:schemeClr val="accent2"/></a:gs></a:gsLst><a:lin ang="{ang}" scaled="0"/></a:gradFill>')
    radial = ('<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFFFF"/></a:gs><a:gs pos="100000"><a:schemeClr val="accent3"/></a:gs></a:gsLst>'
              '<a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path></a:gradFill>')
    styled = ('<p:style><a:lnRef idx="2"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef>'
              '<a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>')
    words = lambda t: f'<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/>{run(t)}</a:p></p:txBody>'
    group = ('<p:grpSp><p:nvGrpSpPr><p:cNvPr id="60" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>'
             '<a:xfrm><a:off x="8382000" y="4267200"/><a:ext cx="2971800" cy="1485900"/><a:chOff x="0" y="0"/><a:chExt cx="5943600" cy="2971800"/></a:xfrm></p:grpSpPr>'
             + shape(61, "In a group", "rect", xfrm(0, 0, 5943600, 2971800), solid("bg2"), ln("tx2", 25400))
             + shape(62, "In a group", "ellipse", xfrm(457200, 457200, 2057400, 2057400), solid("accent4"), "<a:ln><a:noFill/></a:ln>")
             + shape(63, "In a group", "triangle", xfrm(3200400, 457200, 2286000, 2057400), solid("accent6"), "<a:ln><a:noFill/></a:ln>")
             + '</p:grpSp>')
    two = slide(
        title("Fills, lines, turns and groups")
        + shape(10, "Left to right", "roundRect", xfrm(838200, 1752600, 2286000, 1066800), grad(0), "<a:ln><a:noFill/></a:ln>", words("Left to right"))
        + shape(11, "Top to bottom", "roundRect", xfrm(3352800, 1752600, 2286000, 1066800), grad(5400000), "<a:ln><a:noFill/></a:ln>", words("Top to bottom"), '<a:gd name="adj" fmla="val 50000"/>')
        + shape(12, "From the middle", "ellipse", xfrm(5867400, 1752600, 2286000, 1066800), radial, ln("accent3"), words("From the middle"))
        + shape(13, "Styled", "rect", xfrm(8382000, 1752600, 2971800, 1066800), text=words("Fill, line and text from its style"), style=styled)
        + shape(20, "Turned", "rightArrow", xfrm(838200, 3276600, 1905000, 914400, rot=2700000), solid("accent2"), ln("tx2"), words("Turned"))
        + shape(21, "Flipped", "rtTriangle", xfrm(3352800, 3200400, 1905000, 1066800, flip=' flipH="1"'), solid("accent3"), ln("tx2"), words("Flipped"))
        + shape(22, "Upside down", "rtTriangle", xfrm(5867400, 3200400, 1905000, 1066800, flip=' flipV="1"'), solid("accent5"), ln("tx2"), words("Upside down"))
        + shape(23, "Half clear", "ellipse", xfrm(4876800, 3429000, 1447800, 1447800), solid("accent4", '<a:alpha val="50000"/>'), "<a:ln><a:noFill/></a:ln>")
        + shape(30, "Custom", "", xfrm(838200, 4648200, 2743200, 1371600), solid("accent1"), ln("tx2", 38100), geometry=custom)
        + shape(31, "Arc", "", xfrm(4038600, 4953000, 1066800, 1066800), "<a:noFill/>", ln("accent2", 57150), geometry=arc)
        + ('<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="40" name="Connector"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>'
           + xfrm(5562600, 5029200, 2286000, 914400) + '<a:prstGeom prst="line"><a:avLst/></a:prstGeom>' + ln("accent5", 38100) + '</p:spPr></p:cxnSp>')
        + ('<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="41" name="Connector"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>'
           + xfrm(5562600, 5029200, 2286000, 914400, flip=' flipV="1"') + '<a:prstGeom prst="straightConnector1"><a:avLst/></a:prstGeom>' + ln("accent3", 38100) + '</p:spPr></p:cxnSp>')
        + group,
        background=('<p:bg><p:bgPr><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="bg1"/></a:gs><a:gs pos="100000"><a:schemeClr val="bg2"><a:lumMod val="90000"/></a:schemeClr></a:gs></a:gsLst>'
                    '<a:lin ang="5400000" scaled="0"/></a:gradFill><a:effectLst/></p:bgPr></p:bg>'))
    def stroke(pid, x, y, cx, cy, colour, width, extra, preset="line", flip=""):
        return (f'<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="{pid}" name="Line {pid}"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>'
                + xfrm(x, y, cx, cy, flip=flip) + f'<a:prstGeom prst="{preset}"><a:avLst/></a:prstGeom>'
                + f'<a:ln w="{width}">{solid(colour)}{extra}</a:ln></p:spPr></p:cxnSp>')
    lines = ""
    dashes = ["dot", "dash", "lgDash", "dashDot", "lgDashDotDot", "sysDash", "sysDot"]
    for n, dash in enumerate(dashes):
        lines += stroke(10 + n, 838200, 1905000 + n * 457200, 4572000, 0, "tx2", 38100, f'<a:prstDash val="{dash}"/>')
    ends = [("triangle", "med", "none", ""), ("stealth", "lg", "oval", "sm"), ("arrow", "med", "arrow", "med"),
            ("diamond", "med", "triangle", "sm"), ("oval", "lg", "stealth", "med")]
    for n, (tail, tail_size, head, head_size) in enumerate(ends):
        head_end = f'<a:headEnd type="{head}" w="{head_size}" len="{head_size}"/>' if head != "none" else ""
        lines += stroke(30 + n, 6096000, 1905000 + n * 533400, 4572000, 0, "accent1", 28575,
                        head_end + f'<a:tailEnd type="{tail}" w="{tail_size}" len="{tail_size}"/>')
    lines += stroke(40, 6096000, 4724400, 2286000, 1066800, "accent2", 38100, '<a:prstDash val="dash"/><a:tailEnd type="triangle"/>')
    lines += shape(41, "Arc", "", xfrm(9144000, 4724400, 1066800, 1066800), "<a:noFill/>",
                   f'<a:ln w="19050">{solid("accent5")}<a:headEnd type="triangle"/><a:tailEnd type="triangle"/></a:ln>', geometry=arc)
    lines += shape(42, "Dashed box", "roundRect", xfrm(838200, 5257800, 4572000, 762000), "<a:noFill/>",
                   f'<a:ln w="28575">{solid("accent3")}<a:prstDash val="lgDash"/></a:ln>')
    three = slide(title("Dashes and arrowheads") + lines)
    names = ["pct5", "pct20", "pct50", "pct75", "ltHorz", "dkVert", "ltDnDiag", "wdUpDiag",
             "smGrid", "lgGrid", "diagCross", "smCheck", "lgCheck", "solidDmnd", "dotGrid", "dashHorz",
             "dashDnDiag", "smConfetti", "lgConfetti", "horzBrick", "diagBrick", "plaid", "sphere", "weave",
             "divot", "shingle", "wave", "trellis", "zigZag", "dashUpDiag", "openDmnd", "dotDmnd"]
    swatches = ""
    for n, name in enumerate(names):
        patt = (f'<a:pattFill prst="{name}"><a:fgClr><a:schemeClr val="{"tx2" if n % 2 == 0 else "accent1"}"/></a:fgClr>'
                f'<a:bgClr><a:schemeClr val="{"bg1" if n % 3 else "bg2"}"/></a:bgClr></a:pattFill>')
        swatches += shape(10 + n, f"Pattern {name}", "ellipse" if n % 5 == 4 else "rect",
                          xfrm(838200 + (n % 8) * 1333500, 1752600 + (n // 8) * 1219200, 1143000, 1066800), patt, ln("tx2", 12700))
    four = slide(title("Pattern fills") + swatches)
    def sheet(heading, presets, columns=10, first=10):
        cells = ""
        wide = 10515600 // columns
        for n, preset in enumerate(presets):
            line = preset.startswith(("bent", "curvedConnector")) or preset.endswith(("Bracket", "Brace"))
            cells += shape(first + n, preset, preset,
                           xfrm(838200 + (n % columns) * wide, 1752600 + (n // columns) * 1066800, wide - 228600, 838200),
                           "<a:noFill/>" if line else solid("accent1" if n % 2 == 0 else "accent6"), ln("tx2", 12700))
        return slide(title(heading) + cells)
    five = sheet("Connectors, arrows, corners and rounds", [
        "bentConnector2", "bentConnector3", "bentConnector4", "bentConnector5", "curvedConnector2", "curvedConnector3",
        "curvedConnector4", "leftRightArrow", "upDownArrow", "notchedRightArrow", "stripedRightArrow", "quadArrow",
        "snip1Rect", "snip2SameRect", "snip2DiagRect", "snipRoundRect", "plaque", "foldedCorner", "pie", "chord",
        "arc", "blockArc", "teardrop", "heart", "moon", "can", "cube", "bevel", "lightningBolt", "heptagon",
        "decagon", "dodecagon", "star7", "star10", "star12", "star16", "star24", "star32", "leftBracket", "rightBracket"])
    six = sheet("Braces, callouts, flow charts and signs", [
        "leftBrace", "rightBrace", "bracketPair", "wedgeRectCallout", "wedgeRoundRectCallout", "wedgeEllipseCallout",
        "borderCallout1", "callout1", "accentCallout1", "accentBorderCallout1", "borderCallout2", "callout2",
        "accentCallout2", "accentBorderCallout2", "flowChartInputOutput", "flowChartPreparation", "flowChartManualInput",
        "flowChartManualOperation", "flowChartOffpageConnector", "flowChartPunchedCard", "flowChartCollate",
        "flowChartExtract", "flowChartMerge", "flowChartSort", "flowChartPredefinedProcess", "flowChartInternalStorage",
        "flowChartTerminator", "flowChartDocument", "flowChartDelay", "flowChartOnlineStorage", "flowChartDisplay",
        "flowChartMagneticDrum", "flowChartMagneticDisk", "flowChartSummingJunction", "flowChartOr", "mathPlus",
        "mathMinus", "mathEqual", "mathDivide"])
    def cast(blur, dist, direction, alpha=40, extra=""):
        return (f'<a:effectLst><a:outerShdw blurRad="{blur}" dist="{dist}" dir="{direction}" algn="tl"{extra}>'
                f'<a:srgbClr val="000000"><a:alpha val="{alpha}000"/></a:srgbClr></a:outerShdw></a:effectLst>')
    shadowed = (shape(10, "Soft", "roundRect", xfrm(838200, 1905000, 2286000, 1371600), solid("accent1"), cast(127000, 76200, 2700000))
                + shape(11, "Sharp", "ellipse", xfrm(3657600, 1905000, 2286000, 1371600), solid("accent6"), cast(0, 101600, 2700000, 60))
                + shape(12, "Turned", "star5", xfrm(6477000, 1905000, 1676400, 1371600, 1800000), solid("accent2"), cast(63500, 76200, 5400000, 50))
                + shape(13, "Line", "line", xfrm(8686800, 1905000, 2590800, 1371600), "", ln("accent5", 57150).replace("</a:ln>", "</a:ln>" + cast(50800, 50800, 2700000, 50)))
                + shape(14, "Ring", "donut", xfrm(838200, 3733800, 1676400, 1676400), solid("accent3"),
                        '<a:effectLst><a:glow rad="139700"><a:srgbClr val="F2B134"><a:alpha val="60000"/></a:srgbClr></a:glow></a:effectLst>')
                + box(15, xfrm(3048000, 3733800, 8229600, 1676400),
                      f'<a:p>{run("Soft shadow on text", ' sz="4000" b="1">' + cast(50800, 38100, 2700000, 45))}</a:p>'
                      + f'<a:p>{run("and a sharp one", ' sz="3200">' + cast(0, 25400, 2700000, 60))}</a:p>'))
    seven = slide(title("Shadows and a glow") + shadowed)
    eight = sheet("Rarer shapes", [
        "corner", "diagStripe", "halfFrame", "nonIsoscelesTrapezoid", "flowChartOfflineStorage", "lineInv", "pieWedge",
        "mathMultiply", "bentUpArrow", "leftUpArrow", "leftRightUpArrow", "bentArrow", "uturnArrow", "rightArrowCallout",
        "leftArrowCallout", "upArrowCallout", "downArrowCallout", "callout3", "borderCallout3", "accentCallout3",
        "accentBorderCallout3", "wave", "doubleWave", "flowChartPunchedTape", "horizontalScroll", "verticalScroll",
        "irregularSeal1", "irregularSeal2", "cloud", "cloudCallout", "sun", "smileyFace", "noSmoking"], columns=9)
    def grouped(first, frame, inner=""):
        """A group of a box, a circle at its left and a triangle at its right, 6,000,000 by 3,000,000 inside."""
        x, y, cx, cy, extra = frame
        return (f'<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{first}" name="Group {first}"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>'
                f'<a:xfrm{extra}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/><a:chOff x="0" y="0"/><a:chExt cx="6000000" cy="3000000"/></a:xfrm></p:grpSpPr>'
                + shape(first + 1, "Box", "rect", xfrm(0, 0, 6000000, 3000000), solid("bg2"), ln("tx2", 25400))
                + shape(first + 2, "Circle", "ellipse", xfrm(400000, 800000, 1400000, 1400000), solid("accent4"), "<a:ln><a:noFill/></a:ln>")
                + shape(first + 3, "Arrow", "rightArrow", xfrm(2400000, 400000, 3200000, 1000000), solid("accent6"), "<a:ln><a:noFill/></a:ln>", words("Right"))
                + inner + '</p:grpSp>')
    nine = slide(
        title("Turned and flipped groups")
        + grouped(10, (838200, 1905000, 2743200, 1371600, ""))
        + grouped(20, (4648200, 1905000, 2743200, 1371600, ' rot="1800000"'))
        + grouped(30, (8458200, 1905000, 2743200, 1371600, ' flipH="1"'))
        + grouped(40, (838200, 4267200, 2743200, 1371600, ' flipV="1"'))
        + grouped(50, (4648200, 4267200, 2743200, 1371600, ' rot="16200000"'))
        + grouped(60, (8458200, 4267200, 2743200, 1371600, ' rot="2700000"'),
                  grouped(70, (3600000, 1700000, 2000000, 1000000, ' rot="5400000"'))))
    ten = sheet("The last shapes", [
        "leftRightArrowCallout", "upDownArrowCallout", "quadArrowCallout", "circularArrow", "leftCircularArrow", "leftRightCircularArrow",
        "curvedRightArrow", "curvedLeftArrow", "curvedUpArrow", "curvedDownArrow", "swooshArrow", "bracePair", "curvedConnector5",
        "ribbon", "ribbon2", "ellipseRibbon", "ellipseRibbon2", "leftRightRibbon", "flowChartMultidocument", "flowChartMagneticTape",
        "actionButtonBlank", "actionButtonHome", "actionButtonHelp", "actionButtonInformation", "actionButtonForwardNext",
        "actionButtonBackPrevious", "actionButtonEnd", "actionButtonBeginning", "actionButtonReturn", "actionButtonDocument",
        "actionButtonSound", "actionButtonMovie", "gear6", "gear9", "funnel", "mathNotEqual", "cornerTabs", "squareTabs", "plaqueTabs",
        "chartX", "chartStar", "chartPlus"], columns=11)
    def inner(blur, dist, direction, alpha=55):
        return (f'<a:effectLst><a:innerShdw blurRad="{blur}" dist="{dist}" dir="{direction}">'
                f'<a:srgbClr val="000000"><a:alpha val="{alpha}000"/></a:srgbClr></a:innerShdw></a:effectLst>')
    ready = ('<a:effectLst><a:prstShdw prst="shdw1" dist="101600" dir="2700000">'
             '<a:srgbClr val="1F2A44"><a:alpha val="70000"/></a:srgbClr></a:prstShdw></a:effectLst>')
    sunk = (shape(10, "Soft", "roundRect", xfrm(838200, 1905000, 2286000, 1371600), solid("accent1"), inner(127000, 76200, 2700000))
            + shape(11, "Sharp", "ellipse", xfrm(3657600, 1905000, 2286000, 1371600), solid("accent6"), inner(0, 101600, 2700000, 60))
            + shape(12, "Turned", "star5", xfrm(6477000, 1905000, 1676400, 1371600, 1800000), solid("accent2"), inner(63500, 76200, 5400000))
            + shape(13, "All round", "rect", xfrm(8686800, 1905000, 2590800, 1371600), solid("accent5"), inner(190500, 0, 0, 70))
            + shape(14, "Ring", "donut", xfrm(838200, 3733800, 1676400, 1676400), solid("accent3"), inner(63500, 50800, 2700000))
            + shape(15, "Ready-made", "roundRect", xfrm(3657600, 3886200, 2286000, 1371600), solid("accent4"), ready))
    eleven = slide(title("Shadows inside") + sunk)
    return [(one, 2, []), (two, 2, []), (three, 2, []), (four, 2, []), (five, 2, []), (six, 2, []), (seven, 2, []), (eight, 2, []), (nine, 2, []), (ten, 2, []), (eleven, 2, [])]


def pictures():
    image = [("rId2", "image", "../media/image1.png")]
    fill = '<a:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>'
    label = lambda pid, x, t: box(pid, xfrm(x, 4343400, 2438400, 457200), f'<a:p><a:pPr algn="ctr"/>{run(t, " sz=\"1400\"")}</a:p>')
    one = slide(
        title("Pictures")
        + pic(10, "rId2", xfrm(838200, 1981200, 2438400, 2133600)) + label(11, 838200, "Stretched to its box")
        + pic(12, "rId2", xfrm(3505200, 1981200, 2438400, 2133600), '<a:srcRect l="50000" t="50000"/>') + label(13, 3505200, "Cropped to one quarter")
        + pic(14, "rId2", xfrm(6172200, 1981200, 2438400, 2133600, rot=900000)) + label(15, 6172200, "Turned")
        + shape(16, "Filled", "ellipse", xfrm(8839200, 1981200, 2438400, 2133600), fill, ln("tx2", 38100)) + label(17, 8839200, "Filling a shape"))
    two = slide(
        box(10, xfrm(838200, 2514600, 10515600, 1828800),
            f'<a:p><a:pPr algn="ctr"/>{run("A picture behind the whole slide", ">" + solid("FFFFFF") + "<a:latin typeface=\"Source Serif 4\"/>").replace("<a:rPr lang=\"en-AU\">", "<a:rPr lang=\"en-AU\" sz=\"4800\" b=\"1\">")}</a:p>',
            'wrap="square" anchor="ctr"', fill=solid("000000", '<a:alpha val="45000"/>')),
        background=f'<p:bg><p:bgPr>{fill}<a:effectLst/></p:bgPr></p:bg>')
    def framed(pid, frame, geometry, extra="", blip=""):
        return (f'<p:pic><p:nvPicPr><p:cNvPr id="{pid}" name="Picture {pid}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>'
                f'<p:blipFill><a:blip r:embed="rId2">{blip}</a:blip><a:stretch><a:fillRect/></a:stretch></p:blipFill>'
                f'<p:spPr>{frame}<a:prstGeom prst="{geometry}"><a:avLst/></a:prstGeom>{extra}</p:spPr></p:pic>')
    soft = ('<a:effectLst><a:outerShdw blurRad="127000" dist="63500" dir="2700000" algn="tl">'
            '<a:srgbClr val="000000"><a:alpha val="45000"/></a:srgbClr></a:outerShdw></a:effectLst>')
    three = slide(
        title("Framed pictures")
        + framed(10, xfrm(838200, 1981200, 2438400, 2133600), "roundRect", ln("FFFFFF", 76200) + soft) + label(11, 838200, "Rounded, edged, shadowed")
        + framed(12, xfrm(3505200, 1981200, 2438400, 2133600), "ellipse", ln("tx2", 38100)) + label(13, 3505200, "In an ellipse")
        + framed(14, xfrm(6172200, 1981200, 2438400, 2133600), "snip2DiagRect", soft) + label(15, 6172200, "Corners cut")
        + shape(18, "Behind", "rect", xfrm(8686800, 2362200, 2743200, 762000), solid("accent2"))
        + framed(16, xfrm(8839200, 1981200, 2438400, 2133600), "rect", "", '<a:alphaModFix amt="50000"/>') + label(17, 8839200, "Half see-through"))
    edged = '<a:effectLst><a:softEdge rad="254000"/></a:effectLst>'
    mirrored = ('<a:effectLst><a:reflection blurRad="6350" stA="52000" endA="300" endPos="35000" dir="5400000" sy="-100000" '
                'algn="bl" rotWithShape="0"/></a:effectLst>')
    small = lambda pid, x, y, blip: framed(pid, xfrm(x, y, 1143000, 990600), "rect", "", blip)
    two_colours = '<a:duotone><a:srgbClr val="1F3864"/><a:srgbClr val="FFF2CC"/></a:duotone>'
    clear_green = '<a:clrChange><a:clrFrom><a:srgbClr val="26A65B"/></a:clrFrom><a:clrTo><a:srgbClr val="26A65B"><a:alpha val="0"/></a:srgbClr></a:clrTo></a:clrChange>'
    four = slide(
        title("Soft edges, reflections and colours")
        + framed(10, xfrm(838200, 1981200, 2438400, 2133600), "rect", edged) + label(11, 838200, "Soft edge")
        + framed(12, xfrm(3505200, 1981200, 2438400, 2133600), "ellipse", edged) + label(13, 3505200, "Soft, in an ellipse")
        + framed(14, xfrm(6172200, 1981200, 2438400, 1676400), "roundRect", mirrored)
        + shape(18, "Mirrored", "rect", xfrm(8839200, 1981200, 990600, 990600), solid("accent2"), "", "", "", None).replace("</p:spPr>", mirrored + "</p:spPr>")
        + small(20, 838200, 5029200, "<a:grayscl/>") + small(21, 2133600, 5029200, two_colours)
        + small(22, 3429000, 5029200, '<a:biLevel thresh="50000"/>') + small(23, 4724400, 5029200, '<a:lum bright="70000" contrast="-70000"/>')
        + shape(25, "Behind", "rect", xfrm(5943600, 5257800, 1295400, 533400), solid("accent2"))
        + small(24, 6019800, 5029200, clear_green)
        + box(26, xfrm(7391400, 5257800, 3962400, 533400), f'<a:p>{run("Grey, two colours, black and white, washed out, green cleared", " sz=\"1400\"")}</a:p>'))
    blurred = '<a:effectLst><a:blur rad="254000" grow="1"/></a:effectLst>'
    hazy = lambda pid, preset, x, colour: shape(pid, "Blurred", preset, xfrm(x, 1981200, 2438400, 2133600), solid(colour), "", "", "", None).replace("</p:spPr>", blurred + "</p:spPr>")
    five = slide(
        title("Blur")
        + hazy(10, "ellipse", 838200, "accent1") + label(11, 838200, "A blurred ellipse")
        + hazy(12, "rect", 3505200, "accent2") + label(13, 3505200, "A blurred box")
        + framed(14, xfrm(6172200, 1981200, 2438400, 2133600), "rect", blurred) + label(15, 6172200, "A blurred picture"))
    # Solid shapes: a raised edge, depth, and faces turned by a camera.
    camera = lambda prst, light="t": f'<a:scene3d><a:camera prst="{prst}"/><a:lightRig rig="threePt" dir="{light}"/></a:scene3d>'
    words = lambda t: f'<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/>{run(t, ">" + solid("FFFFFF"))}</a:p></p:txBody>'
    made = lambda pid, preset, frame, colour, extra, text="": shape(pid, "Solid", preset, frame, solid(colour), "", text, "", None).replace("</p:spPr>", extra + "</p:spPr>")
    edge = '<a:sp3d><a:bevelT w="165100" h="76200"/></a:sp3d>'
    side = 1371600
    six = slide(
        title("Bevels and 3D")
        + made(10, "roundRect", xfrm(838200, 1828800, 2133600, 1066800), "accent1", camera("orthographicFront", "tl") + edge, words("Raised"))
        + made(11, "ellipse", xfrm(838200, 3200400, 2133600, 1371600), "accent2", camera("orthographicFront") + edge)
        + made(12, "rect", xfrm(3505200, 2133600, 1828800, 1066800), "accent3", camera("obliqueTopRight") + '<a:sp3d extrusionH="762000"/>', words("Deep"))
        + made(13, "star5", xfrm(3505200, 3581400, 1371600, 1371600), "accent4", camera("obliqueBottomRight") + '<a:sp3d extrusionH="508000"><a:extrusionClr><a:srgbClr val="7F6000"/></a:extrusionClr></a:sp3d>')
        # Three faces of a box, each turned by its camera.
        + made(14, "rect", xfrm(6400800, 2743200, side, side), "accent1", camera("isometricLeftDown"), words("Left"))
        + made(15, "rect", xfrm(7370445, 2743200, side, side), "accent2", camera("isometricRightUp"), words("Right"))
        + made(16, "rect", xfrm(6885622, 1903445, side, side), "accent5", camera("isometricTopUp"), words("Top"))
        + made(17, "rect", xfrm(9296400, 1828800, 1828800, 1066800), "accent6", camera("isometricOffAxis2Left") + '<a:sp3d extrusionH="381000"><a:bevelT/></a:sp3d>', words("Turned"))
        + framed(18, xfrm(9296400, 3505200, 1828800, 1600200), "rect", camera("perspectiveContrastingRightFacing") + '<a:sp3d extrusionH="190500"/>')
        # Swung and tipped under a camera close by: the near side is larger.
        + made(19, "roundRect", xfrm(838200, 5029200, 2438400, 1219200), "accent5", '<a:scene3d><a:camera prst="perspectiveFront" fov="4800000"><a:rot lat="1200000" lon="2400000" rev="0"/></a:camera><a:lightRig rig="threePt" dir="tl"/></a:scene3d><a:sp3d extrusionH="457200"><a:bevelT/></a:sp3d>', words("Near and far")))
    return [(one, 2, image), (two, 2, image), (three, 2, image), (four, 2, image), (five, 2, image), (six, 2, image)]


def morph():
    """Two slides that share a box, its words and a picture; the second comes in by Morph.
    Then three that share two lines of words: the fourth comes in by Morph word by word, and
    the fifth letter by letter."""
    image = [("rId2", "image", "../media/image1.png")]
    coming = ('<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">'
              '<mc:Choice xmlns:p159="http://schemas.microsoft.com/office/powerpoint/2015/09/main" Requires="p159">'
              '<p:transition spd="slow" xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" p14:dur="2000">'
              '<p159:morph option="byObject"/></p:transition></mc:Choice>'
              '<mc:Fallback><p:transition spd="slow"><p:fade/></p:transition></mc:Fallback></mc:AlternateContent>')
    words = f'<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/>{run("Moves")}</a:p></p:txBody>'
    one = slide(
        title("Morph")
        + shape(10, "Box", "roundRect", xfrm(838200, 1981200, 1828800, 1143000), solid("accent1"), "", words)
        + pic(11, "rId2", xfrm(8534400, 1981200, 1219200, 1066800))
        + shape(12, "Gone", "ellipse", xfrm(838200, 4572000, 1524000, 1143000), solid("accent2")))
    two = slide(
        title("Morph")
        + shape(10, "Box", "roundRect", xfrm(6858000, 3657600, 3657600, 2286000, rot=1800000), solid("accent6"), "", words)
        + pic(11, "rId2", xfrm(838200, 1981200, 3657600, 3200400))
        + shape(13, "New", "star5", xfrm(8839200, 1447800, 1524000, 1524000), solid("accent4")),
        after=coming)
    def by(option):
        return coming.replace('option="byObject"', f'option="{option}"')

    def said(pid, frame, text, size):
        return box(pid, frame, para(text, props=f' sz="{size}"'))

    three = slide(
        title("Morph by word and letter")
        + said(20, xfrm(838200, 1828800, 5334000, 762000), "Grace is free", 2800)
        + said(21, xfrm(838200, 4572000, 5334000, 762000), "LISTEN", 3600))
    four = slide(
        title("Morph by word and letter")
        + said(20, xfrm(4572000, 2743200, 6858000, 1066800), "free Grace is here", 4400)
        + said(21, xfrm(838200, 4572000, 5334000, 762000), "LISTEN", 3600),
        after=by("byWord"))
    five = slide(
        title("Morph by word and letter")
        + said(20, xfrm(4572000, 2743200, 6858000, 1066800), "free Grace is here", 4400)
        + said(21, xfrm(5334000, 4876800, 5334000, 762000), "SILENT", 3600),
        after=by("byChar"))
    return [(one, 2, image), (two, 2, image), (three, 2, image), (four, 2, image), (five, 2, image)]


def video():
    links = [("rId2", "image", "../media/image1.png"), ("rId3", "media", "../media/media1.mp4")]
    clip = ('<p:pic><p:nvPicPr><p:cNvPr id="10" name="Clip"/><p:cNvPicPr/><p:nvPr><a:videoFile r:link="rId3"/>'
            '<p:extLst><p:ext uri="{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}"><p14:media xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" r:embed="rId3">'
            '<p14:trim st="500"/></p14:media></p:ext></p:extLst></p:nvPr></p:nvPicPr>'
            '<p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>'
            f'<p:spPr>{xfrm(3048000, 1714500, 6096000, 3429000)}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>')
    caption = box(11, xfrm(3048000, 4457700, 6096000, 685800),
                  f'<a:p><a:pPr algn="ctr"/>{run("Over the video", ">" + solid("FFFFFF"))}</a:p>',
                  'wrap="square" anchor="ctr"', fill=solid("000000"))
    one = slide(title("A video") + clip + caption)
    # The same video with three sounds: one plays beside it, and the others as well.
    def sound(pid, rid, x):
        return (f'<p:pic><p:nvPicPr><p:cNvPr id="{pid}" name="Sound {pid}"/><p:cNvPicPr/><p:nvPr><a:audioFile r:link="{rid}"/>'
                '<p:extLst><p:ext uri="{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}"><p14:media xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" '
                f'r:embed="{rid}"/></p:ext></p:extLst></p:nvPr></p:nvPicPr>'
                '<p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>'
                f'<p:spPr>{xfrm(x, 5486400, 609600, 609600)}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>')
    sounds = [(f"rId{n + 4}", "media", f"../media/media{n + 2}.mp3") for n in range(3)]
    two = slide(title("A video and three sounds") + clip + "".join(sound(20 + n, f"rId{n + 4}", 3048000 + n * 914400) for n in range(3)))
    # Two videos side by side, both playing with the slide.
    beside = lambda pid, x: (clip.replace('id="10" name="Clip"', f'id="{pid}" name="Clip {pid}"')
                             .replace(xfrm(3048000, 1714500, 6096000, 3429000), xfrm(x, 1714500, 4572000, 2571750)))
    three = slide(title("Two videos") + beside(10, 762000) + beside(30, 6858000))
    return [(one, 2, links), (two, 2, links + sounds), (three, 2, links)]


LINK = "file:///D:/Music/Opening%20song.mp3"


WEB_FILE = "https://example.com/clips/welcome.mp4?size=large"
WEB_PAGE = "https://www.youtube.com/embed/abc123?feature=oembed"


def linked():
    """A sound the file only links to, set to play over three slides, then two plain slides."""
    links = [("rId2", "image", "../media/image1.png"), ("rId3", "audio", LINK), ("rId4", "media", LINK)]
    sound = ('<p:pic><p:nvPicPr><p:cNvPr id="10" name="Opening song.mp3"/><p:cNvPicPr/><p:nvPr><a:audioFile r:link="rId3"/>'
             '<p:extLst><p:ext uri="{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}"><p14:media xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" r:link="rId4"/></p:ext></p:extLst></p:nvPr></p:nvPicPr>'
             '<p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>'
             f'<p:spPr>{xfrm(5638800, 3009900, 914400, 838200)}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>')
    plays = ('<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst>'
             '<p:audio><p:cMediaNode vol="80000" numSld="3"><p:cTn id="2" fill="hold" display="0"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst></p:cTn>'
             '<p:tgtEl><p:spTgt spid="10"/></p:tgtEl></p:cMediaNode></p:audio></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>')
    one = slide(title("A linked sound") + sound, after=plays)
    # A video file on the web, which plays from there; then a video on a web page and a MIDI sound, which don't.
    def clip(pid, kind, link, embed=""):
        kept = (f'<p:extLst><p:ext uri="{{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}}"><p14:media xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" r:embed="{embed}"/></p:ext></p:extLst>'
                if embed else "")
        return (f'<p:pic><p:nvPicPr><p:cNvPr id="{pid}" name="clip {pid}"/><p:cNvPicPr/><p:nvPr><a:{kind}File r:link="{link}"/>{kept}</p:nvPr></p:nvPicPr>'
                '<p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>'
                f'<p:spPr>{xfrm(3048000 + (pid - 10) * 3048000, 2286000, 2438400, 1371600)}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>')
    picture = ("rId2", "image", "../media/image1.png")
    on_web = slide(title("A video file on the web") + clip(10, "video", "rId3"))
    neither = slide(title("An online video and a MIDI sound") + clip(10, "video", "rId3") + clip(11, "audio", "rId4", "rId5"))
    return [(one, 2, links), (slide(title("It carries on")), 2, []), (slide(title("And on")), 2, []),
            (on_web, 2, [picture, ("rId3", "video", WEB_FILE)]),
            (neither, 2, [picture, ("rId3", "video", WEB_PAGE), ("rId4", "audio", "../media/media1.mid"), ("rId5", "media", "../media/media1.mid")])]


STYLE_ID = "{5C22544A-7EE6-4342-B048-85BB5E4F5ABC}"


def borders(sides):
    return "<a:tcBdr>" + "".join(f'<a:{side}><a:ln w="12700" cmpd="sng">{solid("bg1")}</a:ln></a:{side}>' for side in sides) + "</a:tcBdr>"


def part(name, text, fill, sides=()):
    return f'<a:{name}><a:tcTxStyle{text}</a:tcTxStyle><a:tcStyle>{borders(sides) if sides else ""}{fill}</a:tcStyle></a:{name}>'


# A style like the one a new table gets: a header row in the accent colour
# with bold white words, rows in two tints, and white lines between.
TABLE_STYLES = HEAD + (f'<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{STYLE_ID}"><a:tblStyle styleId="{STYLE_ID}" styleName="Medium Style 2 - Accent 1">'
    + part("wholeTbl", '><a:fontRef idx="minor"/><a:schemeClr val="dk1"/>', '<a:fill>' + solid("accent1", '<a:tint val="20000"/>') + '</a:fill>', ("left", "right", "top", "bottom", "insideH", "insideV"))
    + part("band1H", ">", '<a:fill>' + solid("accent1", '<a:tint val="40000"/>') + '</a:fill>')
    + part("firstCol", ' b="on">', "")
    + part("lastRow", ' b="on">', '<a:fill>' + solid("accent1") + '</a:fill>', ("top",)).replace('w="12700"', 'w="38100"').replace('b="on">', 'b="on"><a:schemeClr val="lt1"/>')
    + part("firstRow", ' b="on"><a:schemeClr val="lt1"/>', '<a:fill>' + solid("accent1") + '</a:fill>', ("bottom",)).replace('w="12700"', 'w="38100"')
    + '</a:tblStyle></a:tblStyleLst>')


def cell(text, attrs="", inner="", pattrs="", ppr=""):
    body = para(text, ppr) if text else '<a:p><a:endParaRPr lang="en-AU"/></a:p>'
    return f'<a:tc{attrs}><a:txBody><a:bodyPr/><a:lstStyle/>{body}</a:txBody><a:tcPr{pattrs}>{inner}</a:tcPr></a:tc>'


def table(pid, x, y, widths, rows, flags, style=True):
    grid = "".join(f'<a:gridCol w="{w}"/>' for w in widths)
    body = "".join(f'<a:tr h="{h}">{"".join(cells)}</a:tr>' for h, cells in rows)
    named = f"<a:tableStyleId>{STYLE_ID}</a:tableStyleId>" if style else ""
    return (f'<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{pid}" name="Table"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>'
            f'<p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{sum(widths)}" cy="{sum(h for h, _ in rows)}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table">'
            f'<a:tbl><a:tblPr{flags}>{named}</a:tblPr><a:tblGrid>{grid}</a:tblGrid>{body}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>')


def tables():
    """Tables: a style's header, bands and totals, and cells with a look of their own."""
    right = '<a:pPr algn="r"/>'
    styled = table(10, 838200, 1600200, [3048000, 1524000, 1524000], [
        (457200, [cell("Service"), cell("Adults", ppr=right), cell("Children", ppr=right)]),
        (457200, [cell("Morning"), cell("182", ppr=right), cell("41", ppr=right)]),
        (457200, [cell("Evening"), cell("96", ppr=right), cell("12", ppr=right)]),
        (457200, [cell("Midweek"), cell("38", ppr=right), cell("", ppr=right)]),
        (457200, [cell("Total"), cell("316", ppr=right), cell("53", ppr=right)]),
    ], ' firstRow="1" lastRow="1" firstCol="1" bandRow="1"')
    edge = lambda side, colour, width=25400: f'<a:{side} w="{width}">{solid(colour)}</a:{side}>'
    none = lambda side: f'<a:{side}><a:noFill/></a:{side}>'
    ruled = edge("lnL", "tx2") + edge("lnR", "tx2") + edge("lnT", "tx2") + edge("lnB", "tx2")
    plain = table(20, 7010400, 1600200, [1447800, 1447800, 1447800], [
        (609600, [cell("Across two", ' gridSpan="2"', ruled + solid("accent2")), cell("", ' hMerge="1"'),
                  cell("Down two", ' rowSpan="2"', ruled, ' anchor="ctr"')]),
        (609600, [cell("Bottom", "", ruled, ' anchor="b"'), cell("Wide margins", "", ruled, ' marL="365760" marT="182880"'),
                  cell("", ' vMerge="1"')]),
        (609600, [cell("No lines", "", none("lnL") + none("lnR") + none("lnT") + none("lnB")),
                  cell("Under only", "", none("lnL") + none("lnR") + none("lnT") + edge("lnB", "accent1", 38100)),
                  cell("Tinted", "", ruled + solid("accent1", '<a:lumMod val="20000"/><a:lumOff val="80000"/>'))]),
    ], "", style=False)
    one = slide(title("Tables") + styled + plain)
    return [(one, 2, [])]


def missing():
    """Things Opal doesn't draw, so each is named as missing."""
    chart = ('<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="10" name="Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>'
             + '<p:xfrm><a:off x="838200" y="1825625"/><a:ext cx="4572000" cy="1371600"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">'
             + '<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId9"/></a:graphicData></a:graphic></p:graphicFrame>')
    pattern = '<a:pattFill prst="tartan"><a:fgClr><a:schemeClr val="accent1"/></a:fgClr><a:bgClr><a:schemeClr val="bg1"/></a:bgClr></a:pattFill>'
    one = slide(title("What Opal leaves out") + chart
                + shape(20, "Gear", "gear60", xfrm(6096000, 1825625, 2286000, 1371600), solid("accent2"), ln("tx2"))
                + shape(21, "Pattern", "rect", xfrm(8763000, 1825625, 2286000, 1371600), pattern, ln("tx2"))
                + pic(22, "rId2", xfrm(838200, 3429000, 2286000, 1371600)))
    nowhere = para("A font nobody has", props=">" + '<a:latin typeface="Opal Nowhere Sans"/>')
    two = slide(title("Nothing missing here") + box(30, xfrm(838200, 1825625, 6096000, 914400), nowhere))
    return [(one, 2, [("rId2", "image", "../media/image1.emf")]), (two, 2, [])]


def damaged():
    """Numbers no presentation should hold: Opal draws what it can and never stops."""
    far, none, word = "99999999999999999999", "NaN", "abc"
    dash = lambda width: f'<a:ln w="{width}">{solid("tx2")}<a:prstDash val="dash"/></a:ln>'
    odd = (shape(10, "Tall line", "line", xfrm(838200, 1825625, 4572000, far), line=dash(38100))
           + shape(11, "Far away", "rect", xfrm(838200, "1e308", "-0", 0), solid("accent1"), dash(word))
           + shape(12, "Inside out", "roundRect", xfrm(838200, 1825625, -2286000, -914400), solid("accent2"), dash(far),
                   adjust=f'<a:gd name="adj" fmla="val {far}"/>')
           + shape(13, "No size", "star5", xfrm(none, "inf", none, "-inf", rot="inf"), solid("accent3"), dash("-1"),
                   adjust=f'<a:gd name="adj" fmla="val {none}"/>')
           + shape(14, "Wide", "ellipse", xfrm("-" + far, 3429000, far, 914400, rot=far), solid("accent4"), dash(100000))
           + shape(15, "Thin", "cloud", xfrm(6096000, 1825625, "0.5", "1e-300"), solid("accent5"), ln("tx2"),
                   adjust='<a:gd name="adj" fmla="val -1e308"/>'))
    words = (para("Words of no size", props=f' sz="{none}" spc="inf" baseline="{far}"')
             + para("Words of every size", '<a:pPr marL="' + far + '" indent="-' + far + '"><a:lnSpc><a:spcPts val="' + far + '"/></a:lnSpc></a:pPr>',
                    f' sz="{far}" spc="-{far}">' + f'<a:ln w="{far}">{solid("tx2")}</a:ln>')
             + para("Words as usual"))
    one = slide(title("Numbers that make no sense") + odd
                + box(20, xfrm(6096000, 3429000, 4572000, 1828800), words, f'wrap="square" lIns="{far}" tIns="-{far}" numCol="{far}"'),
                after=f'<p:transition spd="{word}" advTm="{far}"><p:fade/></p:transition>')
    return [(one, 2, [])]


class Parts(zipfile.ZipFile):
    """A zip whose parts all carry one date, so the same input writes the same file."""

    def writestr(self, name, data):
        info = zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0))
        info.compress_type = zipfile.ZIP_DEFLATED
        super().writestr(info, data)


CHART_NS = ('xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" '
            'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"')


def cache(kind, values):
    points = "".join(f'<c:pt idx="{n}"><c:v>{v}</c:v></c:pt>' for n, v in enumerate(values) if v is not None)
    ref, held = ("strRef", "strCache") if kind == "str" else ("numRef", "numCache")
    return f'<c:{ref}><c:f>Sheet1!$A$1</c:f><c:{held}><c:ptCount val="{len(values)}"/>{points}</c:{held}></c:{ref}>'


def ser(n, name, cats, values, colour=None, xs=None, extra="", sizes=None):
    look = f'<c:spPr>{solid(colour)}</c:spPr>' if colour else ""
    large = f'<c:bubbleSize>{cache("num", sizes)}</c:bubbleSize>' if sizes else ""
    data = (f'<c:xVal>{cache("num", xs)}</c:xVal><c:yVal>{cache("num", values)}</c:yVal>{large}' if xs
            else f'<c:cat>{cache("str", cats)}</c:cat><c:val>{cache("num", values)}</c:val>')
    return f'<c:ser><c:idx val="{n}"/><c:order val="{n}"/><c:tx>{cache("str", [name])}</c:tx>{look}{extra}{data}</c:ser>'


def chart_part(plots, title=None, legend=None, text=None):
    """A chart part: `plots` is the plot area's chart elements, already written."""
    heading = ""
    if title is not None:
        heading = ('<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>' + title + '</a:t></a:r></a:p></c:rich></c:tx></c:title>'
                   if title else '<c:title/>')
    key = f'<c:legend><c:legendPos val="{legend}"/></c:legend>' if legend else ""
    words = f'<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr>{solid(text)}</a:defRPr></a:pPr></a:p></c:txPr>' if text else ""
    return HEAD + (f'<c:chartSpace {CHART_NS}><c:chart>{heading}<c:plotArea><c:layout/>{plots}'
                   f'<c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/></c:valAx></c:plotArea>{key}</c:chart>{words}</c:chartSpace>')


def graphic(pid, name, frame, rid):
    return (f'<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{pid}" name="{name}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>'
            f'<p:xfrm><a:off x="{frame[0]}" y="{frame[1]}"/><a:ext cx="{frame[2]}" cy="{frame[3]}"/></p:xfrm>'
            '<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">'
            f'<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="{rid}"/></a:graphicData></a:graphic></p:graphicFrame>')


MONTHS = ["January", "February", "March", "April"]
LABELS = '<c:dLbls><c:showVal val="1"/></c:dLbls>'


def graphs():
    """Slides of graphs, and the chart parts they show."""
    whole = (W // 16, H // 6, W * 7 // 8, H * 3 // 4)
    left = (W // 24, H // 6, W * 11 // 24, H * 3 // 4)
    right = (W // 2, H // 6, W * 11 // 24, H * 3 // 4)
    morning = [120, 135, 150, 142]
    evening = [80, 95, 70, 110]
    online = [30, 45, 60, 75]
    three = lambda extra="": (ser(0, "Morning", MONTHS, morning, extra=extra) + ser(1, "Evening", MONTHS, evening, extra=extra)
                              + ser(2, "Online", MONTHS, online, extra=extra))
    parts = {
        # Columns side by side, with a heading, a key and each value written.
        "chart1.xml": chart_part(f'<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{three()}{LABELS}</c:barChart>',
                                 "Attendance", "b"),
        # Bars lying across, stacked; and columns as shares of the whole.
        "chart2.xml": chart_part(f'<c:barChart><c:barDir val="bar"/><c:grouping val="stacked"/>{three()}{LABELS}</c:barChart>',
                                 "Stacked", "r"),
        "chart3.xml": chart_part(f'<c:barChart><c:barDir val="col"/><c:grouping val="percentStacked"/>{three()}</c:barChart>',
                                 "Shares", "t"),
        # Lines with markers and a gap, over columns; values below zero.
        "chart4.xml": chart_part(
            '<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>' + ser(0, "Giving", MONTHS, [40, -25, 60, 35], "2E75B6") + '</c:barChart>'
            '<c:lineChart><c:grouping val="standard"/>'
            + ser(1, "Target", MONTHS, [30, 30, None, 45], "C00000", extra='<c:marker><c:symbol val="circle"/></c:marker>')
            + '</c:lineChart>', "Columns and a line", "b"),
        "chart5.xml": chart_part(f'<c:areaChart><c:grouping val="stacked"/>{three()}</c:areaChart>', "Stacked areas", "b"),
        # A pie with its slices' shares, and a ring.
        "chart6.xml": chart_part('<c:pieChart><c:varyColors val="1"/>' + ser(0, "Ages", ["Children", "Youth", "Adults", "Seniors"], [18, 12, 48, 22])
                                 + '<c:dLbls><c:showPercent val="1"/></c:dLbls></c:pieChart>', "", "r"),
        "chart7.xml": chart_part('<c:doughnutChart><c:varyColors val="1"/>' + ser(0, "Budget", ["Staff", "Building", "Missions"], [55, 30, 15])
                                 + '<c:holeSize val="60"/></c:doughnutChart>', "Budget", "b"),
        # Points, and points joined up.
        "chart8.xml": chart_part(
            '<c:scatterChart><c:scatterStyle val="lineMarker"/>'
            + ser(0, "Rooms", None, [22, 41, 38, 64, 71, 95], xs=[10, 25, 30, 48, 60, 82], extra='<c:spPr><a:ln><a:noFill/></a:ln></c:spPr>')
            + ser(1, "Trend", None, [18, 96], xs=[8, 85], extra='<c:marker><c:symbol val="none"/></c:marker>')
            + '</c:scatterChart>', "Seats and people", "b", "FFFFFF"),
        "chart9.xml": chart_part('<c:lineChart><c:grouping val="standard"/>' + three('<c:marker><c:symbol val="none"/></c:marker>')
                                 + '</c:lineChart>', "Lines", "r", "FFFFFF"),
        # A web, filled; and bubbles as large as their sizes.
        "chart10.xml": chart_part('<c:radarChart><c:radarStyle val="filled"/>'
                                  + ser(0, "This year", ["Welcome", "Music", "Teaching", "Prayer", "Children"], [8, 6, 9, 5, 7])
                                  + ser(1, "Last year", ["Welcome", "Music", "Teaching", "Prayer", "Children"], [5, 8, 6, 7, 4])
                                  + '</c:radarChart>', "How each part went", "b"),
        "chart11.xml": chart_part('<c:bubbleChart>'
                                  + ser(0, "Groups", None, [12, 30, 22, 41], xs=[2, 5, 8, 11], sizes=[4, 16, 9, 25])
                                  + ser(1, "Classes", None, [35, 18, 26], xs=[3, 7, 10], sizes=[9, 4, 12])
                                  + '</c:bubbleChart>', "People, weeks and leaders", "b"),
        # Prices with an open, and without; and a web of lines.
        "chart12.xml": chart_part('<c:stockChart>' + ser(0, "Open", MONTHS, [20, 26, 31, 24]) + ser(1, "High", MONTHS, [29, 34, 33, 30])
                                  + ser(2, "Low", MONTHS, [17, 22, 21, 19]) + ser(3, "Close", MONTHS, [26, 31, 23, 28])
                                  + '</c:stockChart>', "Open, high, low and close"),
        "chart13.xml": chart_part('<c:radarChart><c:radarStyle val="marker"/>'
                                  + ser(0, "Morning", MONTHS + ["May", "June"], [120, 135, 150, 142, 128, 160], extra='<c:marker><c:symbol val="circle"/></c:marker>')
                                  + ser(1, "Evening", MONTHS + ["May", "June"], [80, 95, 70, 110, 90, None])
                                  + '</c:radarChart>', "A web of lines", "r"),
        # A pie with its last slices drawn again as a smaller pie, and
        # with its small ones as a bar.
        "chart14.xml": chart_part('<c:ofPieChart><c:ofPieType val="pie"/><c:varyColors val="1"/>'
                                  + ser(0, "Giving", ["Tithes", "Offerings", "Missions", "Building", "Youth"], [52, 23, 11, 9, 5])
                                  + '<c:dLbls><c:showPercent val="1"/></c:dLbls><c:splitType val="pos"/><c:splitPos val="3"/><c:secondPieSize val="75"/></c:ofPieChart>',
                                  "A pie of a pie", "b"),
        "chart15.xml": chart_part('<c:ofPieChart><c:ofPieType val="bar"/><c:varyColors val="1"/>'
                                  + ser(0, "Giving", ["Tithes", "Offerings", "Missions", "Building", "Youth"], [52, 23, 11, 9, 5])
                                  + '<c:dLbls><c:showVal val="1"/></c:dLbls><c:splitType val="val"/><c:splitPos val="12"/><c:secondPieSize val="60"/></c:ofPieChart>',
                                  "A bar of a pie", "r"),
        # A surface seen from above, and one drawn in space: both show in bands of colour.
        "chart16.xml": chart_part('<c:surfaceChart>' + ser(0, "Front", MONTHS, [2, 6, 9, 5]) + ser(1, "Middle", MONTHS, [5, 12, 18, 9])
                                  + ser(2, "Back", MONTHS, [3, 8, 11, 6]) + '</c:surfaceChart>', "A surface", "r"),
        "chart17.xml": chart_part('<c:surface3DChart><c:wireframe val="0"/>' + ser(0, "Week 1", ["Mon", "Wed", "Fri"], [10, 40, 25]) + ser(1, "Week 2", ["Mon", "Wed", "Fri"], [30, 55, 20])
                                  + '<c:bandFmts><c:bandFmt><c:idx val="0"/><c:spPr>' + solid("1F3864") + '</c:spPr></c:bandFmt></c:bandFmts></c:surface3DChart>',
                                  "A surface in space", "b"),
    }
    link = lambda *numbers: [(f"rId{n + 2}", "chart", f"../charts/chart{number}.xml") for n, number in enumerate(numbers)]
    slides = [
        (slide(graphic(2, "Columns", whole, "rId2")), 0, link(1)),
        (slide(graphic(2, "Stacked", left, "rId2") + graphic(3, "Shares", right, "rId3")), 0, link(2, 3)),
        (slide(graphic(2, "Mixed", left, "rId2") + graphic(3, "Areas", right, "rId3")), 0, link(4, 5)),
        (slide(graphic(2, "Pie", left, "rId2") + graphic(3, "Ring", right, "rId3")), 0, link(6, 7)),
        (slide(graphic(2, "Points", left, "rId2") + graphic(3, "Lines", right, "rId3"),
               background='<p:bg><p:bgPr>' + solid("1F2A44") + '<a:effectLst/></p:bgPr></p:bg>'), 0, link(8, 9)),
        (slide(graphic(2, "Web", left, "rId2") + graphic(3, "Bubbles", right, "rId3")), 0, link(10, 11)),
        (slide(graphic(2, "Prices", left, "rId2") + graphic(3, "Lines web", right, "rId3")), 0, link(12, 13)),
        (slide(graphic(2, "Pie of pie", left, "rId2") + graphic(3, "Bar of pie", right, "rId3")), 0, link(14, 15)),
        (slide(graphic(2, "Surface", left, "rId2") + graphic(3, "Surface in space", right, "rId3")), 0, link(16, 17)),
    ]
    return slides, parts


def effect(spid, preset, kind="clickEffect", paragraph=None, delay=0, behaviours=""):
    """One animation effect on a shape, or on one of its paragraphs."""
    part = f'<p:txEl><p:pRg st="{paragraph}" end="{paragraph}"/></p:txEl>' if paragraph is not None else ""
    return (f'<p:par><p:cTn {preset} fill="hold" nodeType="{kind}"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst>'
            f'<p:set><p:cBhvr><p:cTn dur="1" fill="hold"/><p:tgtEl><p:spTgt spid="{spid}">{part}</p:spTgt></p:tgtEl>'
            '<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set>'
            f'{behaviours}</p:childTnLst></p:cTn></p:par>')


def timing(clicks, opening=False):
    """A slide's timing: each click is a list of (delay, effects) groups. With `opening`, the first starts with the slide."""
    body = ""
    for n, groups in enumerate(clicks):
        inner = "".join(f'<p:par><p:cTn fill="hold"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst>{effects}</p:childTnLst></p:cTn></p:par>'
                        for delay, effects in groups)
        begins = '<p:cond evt="onBegin" delay="0"><p:tn val="2"/></p:cond>' if opening and n == 0 else ""
        body += f'<p:par><p:cTn fill="hold"><p:stCondLst><p:cond delay="indefinite"/>{begins}</p:stCondLst><p:childTnLst>{inner}</p:childTnLst></p:cTn></p:par>'
    return ('<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst>'
            f'<p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{body}</p:childTnLst></p:cTn>'
            '</p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>')


def builds():
    """A slide whose bullets and shapes come in, and go, a click at a time."""
    body = para("First, on a click") + para("Second, on the next") + para("Third, with a star")
    shapes = (title("Builds") + ph(None, 1, "Content", 3, "", f'<p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody>')
              + shape(5, "Star", "star5", xfrm(W * 2 // 3, H // 3, H // 4, H // 4), solid("accent4"), ln("tx2"))
              + shape(6, "Note", "roundRect", xfrm(W // 12, H * 3 // 4, W // 3, H // 8), solid("accent2"),
                      text=f'<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/>{run("Here until the last click", ">" + solid("FFFFFF"))}</a:p></p:txBody>'))
    appear = 'presetID="1" presetClass="entr" presetSubtype="0"'
    fade = 'presetID="10" presetClass="entr" presetSubtype="0"'
    faded = '<p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn dur="500"/><p:tgtEl><p:spTgt spid="5"/></p:tgtEl></p:cBhvr></p:animEffect>'
    leave = 'presetID="1" presetClass="exit" presetSubtype="0"'
    clicks = [
        [(0, effect(3, appear, paragraph=0))],
        [(0, effect(3, appear, paragraph=1))],
        [(0, effect(3, appear, paragraph=2) + effect(5, fade, "withEffect", behaviours=faded))],
        [(0, effect(6, leave))],
    ]
    # One of each effect that moves, all on one click and a second long.
    def lasting(spid, extra=""):
        return f'<p:anim><p:cBhvr><p:cTn dur="1000"/><p:tgtEl><p:spTgt spid="{spid}"/></p:tgtEl></p:cBhvr></p:anim>{extra}'

    kinds = [
        ("Fly", 'presetID="2" presetClass="entr" presetSubtype="8"', ""),
        ("Wipe", 'presetID="22" presetClass="entr" presetSubtype="1"', ""),
        ("Zoom", 'presetID="23" presetClass="entr" presetSubtype="16"', ""),
        ("Float", 'presetID="42" presetClass="entr" presetSubtype="0"', ""),
        ("Split", 'presetID="16" presetClass="entr" presetSubtype="37"', ""),
        ("Spin", 'presetID="8" presetClass="emph" presetSubtype="0"', '<p:animRot by="5400000"><p:cBhvr><p:cTn dur="1000"/></p:cBhvr></p:animRot>'),
    ]
    moving, played = title("Moving"), ""
    for n, (word, preset, extra) in enumerate(kinds):
        spid = 5 + n
        box = xfrm(W // 12 + (n % 3) * W * 7 // 24, H * 3 // 10 + (n // 3) * H * 3 // 10, W // 4, H // 5)
        words = f'<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/>{run(word, ">" + solid("FFFFFF"))}</a:p></p:txBody>'
        moving += shape(spid, word, "roundRect", box, solid(f"accent{n + 1}"), text=words)
        played += effect(spid, preset, "clickEffect" if n == 0 else "withEffect", behaviours=lasting(spid, extra))
    # A list whose lines each come in their own way, on one click.
    lines = (title("Lines") + ph(None, 1, "Content", 3, "", '<p:txBody><a:bodyPr/><a:lstStyle/>'
             + para("This line wipes in from its left") + para("This one splits open from its middle") + para("And this one fades") + '</p:txBody>'))
    fading = '<p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn dur="1000"/><p:tgtEl><p:spTgt spid="3"/></p:tgtEl></p:cBhvr></p:animEffect>'
    by_line = (effect(3, 'presetID="22" presetClass="entr" presetSubtype="8"', paragraph=0, behaviours=lasting(3))
               + effect(3, kinds[4][1], "withEffect", paragraph=1, behaviours=lasting(3))
               + effect(3, fade, "withEffect", paragraph=2, behaviours=fading))
    # One of each look a shape can be uncovered with, all on one click.
    filters = ["blinds(horizontal)", "box(in)", "checkerboard(across)", "circle(out)", "diamond(in)", "dissolve",
               "plus(out)", "randombar(vertical)", "strips(downRight)", "wedge", "wheel(4)", "barn(inHorizontal)"]
    looks, uncovering = title("Looks"), ""
    for n, name in enumerate(filters):
        spid = 5 + n
        box = xfrm(W // 16 + (n % 4) * W * 7 // 32, H * 9 // 32 + (n // 4) * H * 7 // 32, W * 3 // 16, H * 3 // 16)
        words = f'<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/>{run(name.split("(")[0], " sz=\"1400\">" + solid("FFFFFF"))}</a:p></p:txBody>'
        looks += shape(spid, name, "rect", box, solid(f"accent{n % 6 + 1}"), text=words)
        shown = f'<p:animEffect transition="in" filter="{name}"><p:cBhvr><p:cTn dur="1000"/><p:tgtEl><p:spTgt spid="{spid}"/></p:tgtEl></p:cBhvr></p:animEffect>'
        uncovering += effect(spid, 'presetID="3" presetClass="entr" presetSubtype="10"', "clickEffect" if n == 0 else "withEffect", behaviours=shown)
    # Effects that start with the slide and leave their shapes changed: moved, grown, turned and dimmed.
    def target(spid):
        return f'<p:cBhvr><p:cTn dur="1000" fill="hold"/><p:tgtEl><p:spTgt spid="{spid}"/></p:tgtEl></p:cBhvr>'

    def lasting_effect(spid, preset, behaviours, kind="withEffect"):
        return (f'<p:par><p:cTn {preset} fill="hold" nodeType="{kind}"><p:stCondLst><p:cond delay="0"/></p:stCondLst>'
                f'<p:childTnLst>{behaviours}</p:childTnLst></p:cTn></p:par>')

    changes = [
        ("Moves", 'presetID="35" presetClass="path" presetSubtype="0"',
         lambda spid: f'<p:animMotion origin="layout" path="M 0 0 C 0.05 -0.1 0.1 -0.1 0.15 0 L 0.15 0.2 E" pathEditMode="relative">{target(spid)}</p:animMotion>'),
        ("Grows", 'presetID="6" presetClass="emph" presetSubtype="0"',
         lambda spid: f'<p:animScale>{target(spid)}<p:by x="150000" y="150000"/></p:animScale>'),
        ("Turns", 'presetID="8" presetClass="emph" presetSubtype="0"',
         lambda spid: f'<p:animRot by="2700000">{target(spid)}</p:animRot>'),
        ("Dims", 'presetID="9" presetClass="emph" presetSubtype="0"',
         lambda spid: f'<p:set><p:cBhvr><p:cTn dur="1000" fill="hold"/><p:tgtEl><p:spTgt spid="{spid}"/></p:tgtEl><p:attrNameLst><p:attrName>style.opacity</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="0.3"/></p:to></p:set>'),
    ]
    changed, changing = title("Changes"), ""
    for n, (word, preset, behaviour) in enumerate(changes):
        spid = 5 + n
        box = xfrm(W // 12 + n * W * 7 // 32, H * 3 // 8, W // 6, H // 6)
        words = f'<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/>{run(word, ">" + solid("FFFFFF"))}</a:p></p:txBody>'
        changed += shape(spid, word, "roundRect", box, solid(f"accent{n + 1}"), text=words)
        changing += lasting_effect(spid, preset, behaviour(spid))
    # Emphasis that changes a colour: the fill, the line and the words.
    def to_colour(spid, what, colour):
        return (f'<p:animClr clrSpc="rgb" dir="cw"><p:cBhvr><p:cTn dur="1000" fill="hold"/><p:tgtEl><p:spTgt spid="{spid}"/></p:tgtEl>'
                f'<p:attrNameLst><p:attrName>{what}</p:attrName></p:attrNameLst></p:cBhvr><p:to>{colour}</p:to></p:animClr>')

    paints = [
        ("Fill", 'presetID="1" presetClass="emph" presetSubtype="2"', "fillcolor", '<a:schemeClr val="accent2"/>'),
        ("Line", 'presetID="7" presetClass="emph" presetSubtype="2"', "stroke.color", '<a:srgbClr val="D7263D"/>'),
        ("Words", 'presetID="3" presetClass="emph" presetSubtype="2"', "style.color", '<a:srgbClr val="F2B134"/>'),
        ("Empty", 'presetID="1" presetClass="emph" presetSubtype="2"', "fillcolor", '<a:schemeClr val="accent6"/>'),
    ]
    coloured, colouring = title("Colours"), ""
    for n, (word, preset, what, colour) in enumerate(paints):
        spid = 5 + n
        box = xfrm(W // 12 + n * W * 7 // 32, H * 3 // 8, W // 6, H // 6)
        words = f'<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/>{run(word, ">" + solid("FFFFFF" if n < 3 else "1F2A44"))}</a:p></p:txBody>'
        coloured += shape(spid, word, "roundRect", box, solid("accent1") if n < 3 else "<a:noFill/>", ln("tx2", 38100), text=words)
        colouring += lasting_effect(spid, preset, to_colour(spid, what, colour))
    # Words that come in a letter at a time, an eighth of a second apart.
    typed = title("Typed") + globals()["box"](5, xfrm(W // 12, H * 3 // 8, W * 5 // 6, H // 3),
                                 f'<a:p>{run("One letter", ' sz="4000" b="1"')}</a:p><a:p>{run("at a time", ' sz="4000"')}</a:p>')
    typing = ('<p:par><p:cTn presetID="1" presetClass="entr" presetSubtype="0" fill="hold" nodeType="withEffect">'
              '<p:stCondLst><p:cond delay="0"/></p:stCondLst><p:iterate type="lt"><p:tmAbs val="125"/></p:iterate><p:childTnLst>'
              '<p:set><p:cBhvr><p:cTn dur="1" fill="hold"/><p:tgtEl><p:spTgt spid="5"/></p:tgtEl>'
              '<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set>'
              '</p:childTnLst></p:cTn></p:par>')
    return [(slide(shapes, after=timing(clicks)), 1, []),
            (slide(moving, after=timing([[(0, played)]])), 1, []),
            (slide(lines, after=timing([[(0, by_line)]])), 1, []),
            (slide(looks, after=timing([[(0, uncovering)]])), 1, []),
            (slide(changed, after=timing([[(0, changing)]], opening=True)), 1, []),
            (slide(coloured, after=timing([[(0, colouring)]], opening=True)), 1, []),
            (slide(typed, after=timing([[(0, typing)]], opening=True)), 1, [])]


DIAGRAM = "http://schemas.openxmlformats.org/drawingml/2006/diagram"
DRAWN = "http://schemas.microsoft.com/office/drawing/2008/diagram"


def diagrams():
    """A slide with a diagram, kept as its data and as the shapes an app drew it as."""
    frame = (W // 12, H // 4, W * 5 // 6, H // 2)
    wide, tall, gap = frame[2] * 2 // 9, frame[3] // 2, frame[2] // 6
    drawn = ""
    for n, (word, accent) in enumerate([("Gather", "accent1"), ("Grow", "accent2"), ("Go", "accent3")]):
        left = n * (wide + gap)
        words = (f'<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/>'
                 f'{run(word, " sz=\"2800\" b=\"1\">" + solid("FFFFFF"))}</a:p></p:txBody>')
        drawn += shape(n * 2, "", "roundRect", xfrm(left, frame[3] // 4, wide, tall), solid(accent), text=words)
        if n < 2:
            drawn += shape(n * 2 + 1, "", "rightArrow", xfrm(left + wide + gap // 5, frame[3] * 3 // 8, gap * 3 // 5, tall // 2),
                           solid("tx2", '<a:lumMod val="60000"/><a:lumOff val="40000"/>'))
    drawn = drawn.replace("<p:", "<dsp:").replace("</p:", "</dsp:")
    parts = {
        "diagrams/data1.xml": HEAD + (f'<dgm:dataModel xmlns:dgm="{DIAGRAM}" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:ptLst/>'
                                      f'<dgm:extLst><a:ext uri="{DRAWN}"><dsp:dataModelExt xmlns:dsp="{DRAWN}" relId="rId3"/></a:ext></dgm:extLst></dgm:dataModel>'),
        "diagrams/drawing1.xml": HEAD + (f'<dsp:drawing xmlns:dsp="{DRAWN}" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">'
                                         f'<dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>{drawn}</dsp:spTree></dsp:drawing>'),
    }
    graphic = (f'<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Diagram"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>'
               f'<p:xfrm><a:off x="{frame[0]}" y="{frame[1]}"/><a:ext cx="{frame[2]}" cy="{frame[3]}"/></p:xfrm>'
               f'<a:graphic><a:graphicData uri="{DIAGRAM}"><dgm:relIds xmlns:dgm="{DIAGRAM}" r:dm="rId2" r:lo="rId4" r:qs="rId5" r:cs="rId6"/></a:graphicData></a:graphic></p:graphicFrame>')
    links = [("rId2", "diagramData", "../diagrams/data1.xml"),
             ("rId3", "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing", "../diagrams/drawing1.xml")]
    return [(slide(title("A diagram") + graphic), 1, links)], parts


def write(path, slides, media=None, charts=None):
    with Parts(path, "w") as z:
        overrides = "".join(f'<Override PartName="/ppt/slides/slide{n + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>' for n in range(len(slides)))
        overrides += "".join(f'<Override PartName="/ppt/slideLayouts/slideLayout{n + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>' for n in range(len(LAYOUTS)))
        z.writestr("[Content_Types].xml", HEAD + '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
                   '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="emf" ContentType="image/x-emf"/>'
                   '<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>'
                   '<Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>'
                   '<Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>'
                   '<Override PartName="/ppt/tableStyles.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml"/>' + overrides + '</Types>')
        z.writestr("_rels/.rels", rels([("rId1", "officeDocument", "ppt/presentation.xml")]))
        ids = "".join(f'<p:sldId id="{256 + n}" r:id="rId{n + 2}"/>' for n in range(len(slides)))
        z.writestr("ppt/presentation.xml", HEAD + f'<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>'
                   f'<p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="{W}" cy="{H}"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>')
        z.writestr("ppt/_rels/presentation.xml.rels", rels([("rId1", "slideMaster", "slideMasters/slideMaster1.xml")]
                   + [(f"rId{n + 2}", "slide", f"slides/slide{n + 1}.xml") for n in range(len(slides))]
                   + [(f"rId{len(slides) + 2}", "theme", "theme/theme1.xml"), (f"rId{len(slides) + 3}", "tableStyles", "tableStyles.xml")]))
        z.writestr("ppt/tableStyles.xml", TABLE_STYLES)
        z.writestr("ppt/theme/theme1.xml", THEME)
        z.writestr("ppt/slideMasters/slideMaster1.xml", MASTER)
        z.writestr("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels([(f"rId{n + 1}", "slideLayout", f"../slideLayouts/slideLayout{n + 1}.xml") for n in range(len(LAYOUTS))]
                   + [(f"rId{len(LAYOUTS) + 1}", "theme", "../theme/theme1.xml")]))
        for n, xml in enumerate(LAYOUTS):
            z.writestr(f"ppt/slideLayouts/slideLayout{n + 1}.xml", xml)
            z.writestr(f"ppt/slideLayouts/_rels/slideLayout{n + 1}.xml.rels", rels([("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")]))
        for n, (xml, lay, extra) in enumerate(slides):
            z.writestr(f"ppt/slides/slide{n + 1}.xml", xml)
            z.writestr(f"ppt/slides/_rels/slide{n + 1}.xml.rels", rels([("rId1", "slideLayout", f"../slideLayouts/slideLayout{lay + 1}.xml")] + extra))
        for name, data in (media or {}).items():
            z.writestr(f"ppt/media/{name}", data)
        for name, data in (charts or {}).items():
            z.writestr(f"ppt/{name}" if "/" in name else f"ppt/charts/{name}", data)


out = sys.argv[1]
write(f"{out}/text.pptx", text())
write(f"{out}/shapes.pptx", shapes())
write(f"{out}/pictures.pptx", pictures(), {"image1.png": png(240, 210)})
write(f"{out}/tables.pptx", tables())
slides, charts = graphs()
write(f"{out}/graphs.pptx", slides, charts=charts)
slides, parts = diagrams()
write(f"{out}/diagrams.pptx", slides, charts=parts)
write(f"{out}/builds.pptx", builds())
write(f"{out}/morph.pptx", morph(), {"image1.png": png(240, 210)})
write(f"{out}/video.pptx", video(), {"image1.png": png(240, 210), "media1.mp4": b"not a real video",
                                    **{f"media{n + 2}.mp3": b"not a real sound" for n in range(3)}})
write(f"{out}/linked.pptx", linked(), {"image1.png": png(240, 210), "media1.mid": b"MThd" + bytes([0, 0, 0, 6, 0, 0, 0, 1, 0, 96])})
write(f"{out}/damaged.pptx", damaged())
write(f"{out}/missing.pptx", missing(), {"image1.emf": b"\x01\x00\x00\x00 not a picture Opal reads"})
