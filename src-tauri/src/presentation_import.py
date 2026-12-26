import json
import sys
from pathlib import Path

from pptx import Presentation
from pptx.enum.shapes import MSO_SHAPE_TYPE, PP_PLACEHOLDER
from pptx.enum.text import MSO_VERTICAL_ANCHOR, PP_ALIGN
from pptx.oxml.ns import qn


ALIGNMENTS = {
    PP_ALIGN.LEFT: "left",
    PP_ALIGN.CENTER: "center",
    PP_ALIGN.RIGHT: "right",
    PP_ALIGN.JUSTIFY: "justify",
}

VERTICAL_ANCHORS = {
    MSO_VERTICAL_ANCHOR.TOP: "top",
    MSO_VERTICAL_ANCHOR.MIDDLE: "middle",
    MSO_VERTICAL_ANCHOR.BOTTOM: "bottom",
}


def color_hex(color) -> str | None:
    try:
        rgb = color.rgb
        if rgb is not None:
            return f"#{rgb}"
    except Exception:
        pass
    return None


def fill_hex(shape) -> str | None:
    try:
        return color_hex(shape.fill.fore_color)
    except Exception:
        return None


def line_hex(shape) -> str | None:
    try:
        return color_hex(shape.line.color)
    except Exception:
        return None


def luminance(hex_color: str) -> float:
    value = hex_color.lstrip("#")
    if len(value) != 6:
        return 1.0
    red = int(value[0:2], 16) / 255
    green = int(value[2:4], 16) / 255
    blue = int(value[4:6], 16) / 255
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue


def first_run_style(paragraph) -> dict:
    style = {}
    runs = [run for run in paragraph.runs if run.text]
    if not runs:
        return style
    run = runs[0]
    font = run.font
    try:
        if font.size is not None:
            style["fontSize"] = round(font.size.pt, 2)
    except Exception:
        pass
    if font.bold is not None:
        style["bold"] = bool(font.bold)
    if font.italic is not None:
        style["italic"] = bool(font.italic)
    color = color_hex(font.color)
    if color:
        style["color"] = color
    try:
        if font.name:
            style["fontFamily"] = font.name
    except Exception:
        pass
    return style


def extract_text_frame(text_frame, default_font_size: float) -> list[dict]:
    paragraphs = []
    for paragraph in text_frame.paragraphs:
        text = paragraph.text.rstrip()
        if not text.strip():
            continue
        item = {
            "text": text,
            "level": int(paragraph.level or 0),
            "align": ALIGNMENTS.get(paragraph.alignment, "left"),
        }
        item.update(first_run_style(paragraph))
        item.setdefault("fontSize", default_font_size)
        p_pr = paragraph._p.pPr
        item["bullet"] = bool(
            p_pr is not None
            and (
                p_pr.find(qn("a:buChar")) is not None
                or p_pr.find(qn("a:buAutoNum")) is not None
                or (paragraph.level or 0) > 0
            )
        )
        paragraphs.append(item)
    return paragraphs


def extract_table(table) -> dict:
    rows = []
    for row in table.rows:
        rows.append([cell.text.strip() for cell in row.cells])
    return {"rows": rows}


def shape_emu_rect(shape, transform: tuple[float, float, float, float]) -> dict:
    offset_x, offset_y, scale_x, scale_y = transform
    left = int(getattr(shape, "left", 0) or 0)
    top = int(getattr(shape, "top", 0) or 0)
    width = int(getattr(shape, "width", 0) or 0)
    height = int(getattr(shape, "height", 0) or 0)
    return {
        "x": round(offset_x + left * scale_x),
        "y": round(offset_y + top * scale_y),
        "w": round(width * scale_x),
        "h": round(height * scale_y),
    }


def iter_leaf_shapes(
    shapes,
    transform: tuple[float, float, float, float] = (0.0, 0.0, 1.0, 1.0),
    rotation_offset: float = 0.0,
):
    for shape in shapes:
        if shape.shape_type == MSO_SHAPE_TYPE.GROUP:
            group_rect = shape_emu_rect(shape, transform)
            try:
                xfrm = shape._element.grpSpPr.xfrm
                child_offset_x = int(xfrm.chOff.x or 0)
                child_offset_y = int(xfrm.chOff.y or 0)
                child_extent_x = int(xfrm.chExt.cx or 0)
                child_extent_y = int(xfrm.chExt.cy or 0)
            except Exception:
                child_offset_x = child_offset_y = 0
                child_extent_x = child_extent_y = 0
            child_scale_x = (
                group_rect["w"] / child_extent_x
                if child_extent_x
                else transform[2]
            )
            child_scale_y = (
                group_rect["h"] / child_extent_y
                if child_extent_y
                else transform[3]
            )
            child_transform = (
                group_rect["x"] - child_offset_x * child_scale_x,
                group_rect["y"] - child_offset_y * child_scale_y,
                child_scale_x,
                child_scale_y,
            )
            yield from iter_leaf_shapes(
                shape.shapes,
                child_transform,
                rotation_offset + float(getattr(shape, "rotation", 0) or 0),
            )
            continue
        yield (
            shape,
            shape_emu_rect(shape, transform),
            rotation_offset + float(getattr(shape, "rotation", 0) or 0),
        )


def extract_background(slide) -> str:
    containers = []
    if getattr(slide, "follow_master_background", True):
        containers.extend([slide.slide_layout, slide.slide_layout.slide_master])
    else:
        containers.append(slide)
    for container in containers:
        try:
            value = color_hex(container.background.fill.fore_color)
            if value:
                return value
        except Exception:
            continue
    return "#FFFFFF"


def normalize_anchor(value) -> str:
    return VERTICAL_ANCHORS.get(value, "top")


def normalized_margin(value, total: int) -> float:
    try:
        return round(max(0, int(value or 0)) / total, 6)
    except Exception:
        return 0.0


def extract_shape(
    shape,
    slide_number: int,
    order: int,
    slide_width: int,
    slide_height: int,
    assets_dir: Path,
    default_text_color: str,
    emu_rect: dict,
    rotation: float,
) -> dict:
    base = {
        "id": f"slide-{slide_number}-shape-{shape.shape_id}",
        "shapeId": int(shape.shape_id),
        "name": shape.name,
        "order": order,
        "x": round(emu_rect["x"] / slide_width, 6),
        "y": round(emu_rect["y"] / slide_height, 6),
        "w": round(emu_rect["w"] / slide_width, 6),
        "h": round(emu_rect["h"] / slide_height, 6),
        "rotation": round(rotation, 2),
    }

    try:
        if shape.shape_type == MSO_SHAPE_TYPE.PICTURE:
            image = shape.image
            extension = (image.ext or "png").lower()
            filename = f"slide-{slide_number}-shape-{shape.shape_id}.{extension}"
            (assets_dir / filename).write_bytes(image.blob)
            return {
                **base,
                "type": "image",
                "src": f"assets/{filename}",
            }
    except Exception:
        pass

    if getattr(shape, "has_table", False):
        return {
            **base,
            "type": "table",
            "table": extract_table(shape.table),
            "fill": fill_hex(shape) or "#FFFFFF",
            "line": line_hex(shape) or "#B8BDC8",
            "textColor": default_text_color,
        }

    if getattr(shape, "has_chart", False):
        chart_title = ""
        try:
            title_frame = shape.chart.chart_title.text_frame
            chart_title = title_frame.text.strip()
        except Exception:
            pass
        return {
            **base,
            "type": "chart",
            "text": f"图表：{chart_title or shape.name}",
            "textColor": default_text_color,
        }

    if getattr(shape, "has_text_frame", False):
        placeholder_type = (
            getattr(shape.placeholder_format, "type", None)
            if getattr(shape, "is_placeholder", False)
            else None
        )
        is_title = placeholder_type in (
            PP_PLACEHOLDER.TITLE,
            PP_PLACEHOLDER.CENTER_TITLE,
        )
        default_font_size = 30 if is_title else 18
        text_frame = shape.text_frame
        paragraphs = extract_text_frame(text_frame, default_font_size)
        return {
            **base,
            "type": "text",
            "text": "\n".join(item["text"] for item in paragraphs),
            "paragraphs": paragraphs,
            "fill": fill_hex(shape),
            "line": line_hex(shape),
            "textColor": default_text_color,
            "verticalAnchor": normalize_anchor(
                getattr(text_frame, "vertical_anchor", None)
            ),
            "wrap": (
                True
                if text_frame.word_wrap is None
                else bool(text_frame.word_wrap)
            ),
            "padding": {
                "top": normalized_margin(text_frame.margin_top, slide_height),
                "right": normalized_margin(text_frame.margin_right, slide_width),
                "bottom": normalized_margin(
                    text_frame.margin_bottom, slide_height
                ),
                "left": normalized_margin(text_frame.margin_left, slide_width),
            },
        }

    return {
        **base,
        "type": "shape",
        "fill": fill_hex(shape),
        "line": line_hex(shape),
    }


def clear_assets(assets_dir: Path) -> None:
    if not assets_dir.is_dir():
        return
    for entry in assets_dir.iterdir():
        if entry.is_file():
            entry.unlink()


def extract(source: Path, output_dir: Path) -> dict:
    presentation = Presentation(str(source))
    slide_width = int(presentation.slide_width)
    slide_height = int(presentation.slide_height)
    assets_dir = output_dir / "assets"
    assets_dir.mkdir(parents=True, exist_ok=True)
    clear_assets(assets_dir)
    slides = []
    title = source.stem

    for slide_index, slide in enumerate(presentation.slides, start=1):
        background = extract_background(slide)
        default_text_color = "#111827" if luminance(background) > 0.55 else "#F8FAFC"
        elements = []
        for order, (shape, emu_rect, rotation) in enumerate(iter_leaf_shapes(slide.shapes)):
            try:
                elements.append(
                    extract_shape(
                        shape,
                        slide_index,
                        order,
                        slide_width,
                        slide_height,
                        assets_dir,
                        default_text_color,
                        emu_rect,
                        rotation,
                    )
                )
            except Exception as error:
                elements.append(
                    {
                        "id": f"slide-{slide_index}-shape-{shape.shape_id}-error",
                        "shapeId": int(shape.shape_id),
                        "name": shape.name,
                        "order": order,
                        "type": "shape",
                        "x": round(emu_rect["x"] / slide_width, 6),
                        "y": round(emu_rect["y"] / slide_height, 6),
                        "w": round(emu_rect["w"] / slide_width, 6),
                        "h": round(emu_rect["h"] / slide_height, 6),
                        "rotation": round(rotation, 2),
                        "fill": "#FEE2E2",
                        "line": "#EF4444",
                        "text": f"无法读取元素：{error}",
                    }
                )
        if slide_index == 1:
            for element in elements:
                if element.get("type") == "text" and element.get("text", "").strip():
                    title = element["text"].strip().split("\n")[0]
                    break
        slides.append(
            {
                "index": slide_index - 1,
                "number": slide_index,
                "background": background,
                "elements": elements,
            }
        )

    ratio = round(slide_width / slide_height, 6) if slide_height else 1.777778
    return {
        "id": source.stem,
        "title": title,
        "slideWidthEmu": slide_width,
        "slideHeightEmu": slide_height,
        "aspectRatio": ratio,
        "slides": slides,
    }


def main() -> int:
    if len(sys.argv) != 3:
        print("usage: presentation_import.py <source.pptx> <output-dir>", file=sys.stderr)
        return 2
    source = Path(sys.argv[1]).resolve()
    output_dir = Path(sys.argv[2]).resolve()
    if not source.is_file() or source.suffix.lower() != ".pptx":
        print("source must be a .pptx file", file=sys.stderr)
        return 2
    model = extract(source, output_dir)
    (output_dir / "pptx-model.json").write_text(
        json.dumps(model, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )
    (output_dir / "import-result.json").write_text(
        json.dumps(
            {
                "title": model["title"],
                "template": "pptx",
                "slides": len(model["slides"]),
            },
            ensure_ascii=False,
            indent=2,
        ),
        encoding="utf-8",
    )
    print(
        json.dumps(
            {"title": model["title"], "slides": len(model["slides"])},
            ensure_ascii=False,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
