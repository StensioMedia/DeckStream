"""Render the Swedish operator manual from its Markdown source with ReportLab."""
import re
from pathlib import Path
from xml.sax.saxutils import escape

from reportlab.lib import colors
from reportlab.lib.enums import TA_LEFT
from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import ParagraphStyle
from reportlab.lib.units import mm
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.platypus import (
    PageBreak, Paragraph, SimpleDocTemplate, Spacer, Table, TableStyle,
)

ROOT = Path(__file__).resolve().parents[1]
INK = colors.HexColor("#14283A")
BLUE = colors.HexColor("#245979")
RULE = colors.HexColor("#C6D4DE")
WIDTH = A4[0] - 43 * mm


def typography():
    import reportlab
    pdfmetrics.registerFont(TTFont("Body", str(Path(reportlab.__file__).parent / "fonts" / "Vera.ttf")))
    pdfmetrics.registerFont(TTFont("Strong", str(ROOT / "assets/fonts/Inter-Bold.ttf")))
    pdfmetrics.registerFontFamily("Body", normal="Body", bold="Strong")
    base = ParagraphStyle("body", fontName="Body", fontSize=9.6, leading=14.3,
                          textColor=INK, spaceAfter=8, alignment=TA_LEFT)
    return {
        "body": base,
        "h2": ParagraphStyle("h2", parent=base, fontName="Strong", fontSize=24, leading=29, spaceAfter=17),
        "h3": ParagraphStyle("h3", parent=base, fontName="Strong", fontSize=13, leading=17,
                             textColor=BLUE, spaceBefore=9, spaceAfter=6, keepWithNext=True),
        "table": ParagraphStyle("cell", parent=base, fontSize=8.7, leading=12.2, spaceAfter=0),
        "code": ParagraphStyle("code", parent=base, fontName="Courier", fontSize=8.5,
                               leading=12, leftIndent=9, rightIndent=6, borderPadding=7,
                               backColor=colors.HexColor("#EFF4F7"), spaceBefore=5, spaceAfter=15),
    }


def inline(line):
    line = escape(line)
    line = re.sub(r"\*\*(.+?)\*\*", r"<b>\1</b>", line)
    return re.sub(r"`([^`]+)`", r'<font name="Courier" color="#184D70">\1</font>', line)


def make_table(rows, styles):
    rows = [[Paragraph(inline(cell), styles["table"]) for cell in row] for row in rows]
    table = Table(rows, colWidths=[WIDTH * 0.30, WIDTH * 0.70], hAlign="LEFT", repeatRows=1)
    table.setStyle(TableStyle([
        ("VALIGN", (0, 0), (-1, -1), "TOP"),
        ("BACKGROUND", (0, 0), (-1, 0), colors.HexColor("#DBE8F0")),
        ("ROWBACKGROUNDS", (0, 1), (-1, -1), [colors.white, colors.HexColor("#F3F6F8")]),
        ("LINEBELOW", (0, -1), (-1, -1), 0.5, RULE),
        ("TOPPADDING", (0, 0), (-1, -1), 4), ("BOTTOMPADDING", (0, 0), (-1, -1), 4),
        ("LEFTPADDING", (0, 0), (-1, -1), 7), ("RIGHTPADDING", (0, 0), (-1, -1), 7),
    ]))
    return table


def story_from(lines, styles):
    flow, rows, code = [], [], None
    for line in lines:
        if line.startswith("```"):
            if code is None:
                code = []
            else:
                flow.append(Paragraph("<br/>".join(escape(v) for v in code), styles["code"]))
                code = None
            continue
        if code is not None:
            code.append(line)
            continue
        if line.startswith("|"):
            fields = [cell.strip() for cell in line.strip("|").split("|")]
            if not all(re.fullmatch(r":?-+:?", cell) for cell in fields):
                rows.append(fields)
            continue
        if rows:
            flow.extend([make_table(rows, styles), Spacer(1, 9)])
            rows = []
        if not line or line.startswith("# ") or line.startswith("Användarmanual för Windows"):
            continue
        if line.startswith("## "):
            if flow:
                flow.append(PageBreak())
            flow.append(Paragraph(inline(line[3:]), styles["h2"]))
        elif line.startswith("### "):
            flow.append(Paragraph(inline(line[4:]), styles["h3"]))
        else:
            flow.append(Paragraph(inline(line), styles["body"]))
    return flow


def decorate(canvas, doc):
    width, height = A4
    left, right = 21 * mm, width - 22 * mm
    canvas.saveState()
    canvas.setFont("Strong", 12)
    canvas.setFillColor(INK)
    canvas.drawString(left, height - 18 * mm, "DeckStream")
    canvas.setFont("Body", 9)
    canvas.setFillColor(BLUE)
    canvas.drawRightString(right, height - 18 * mm, "Användarmanual  /  Windows")
    canvas.setStrokeColor(RULE)
    canvas.line(left, height - 21 * mm, right, height - 21 * mm)
    canvas.line(left, 17 * mm, right, 17 * mm)
    canvas.setFont("Body", 8)
    canvas.drawString(left, 12 * mm, "DeckStream  ·  Stream Deck XL")
    canvas.drawRightString(right, 12 * mm, str(doc.page))
    canvas.restoreState()


def main():
    styles = typography()
    lines = (ROOT / "docs/manual.md").read_text(encoding="utf-8").splitlines()
    pdf = SimpleDocTemplate(str(ROOT / "manual.pdf"), pagesize=A4, leftMargin=19*mm,
                            rightMargin=20*mm, topMargin=30*mm, bottomMargin=23*mm,
                            title="DeckStream · Användarmanual", author="DeckStream")
    pdf.build(story_from(lines + [""], styles), onFirstPage=decorate, onLaterPages=decorate)


if __name__ == "__main__":
    main()
