import json
import math
import os
import sys
import tempfile
from copy import deepcopy
from pathlib import Path

from pptx import Presentation
from pptx.dml.color import RGBColor
from pptx.enum.shapes import MSO_SHAPE_TYPE


def parse_color(value: str) -> RGBColor:
    text = value.strip().lstrip("#")
    if len(text) != 6 or any(character not in "0123456789abcdefABCDEF" for character in text):
        raise ValueError(f"invalid color: {value}")
    return RGBColor.from_string(text.upper())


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


def iter_shapes_with_transform(
    shapes,
    transform: tuple[float, float, float, float] = (0.0, 0.0, 1.0, 1.0),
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
            yield from iter_shapes_with_transform(shape.shapes, child_transform)
            continue
        yield shape, transform


def find_shape(presentation, slide_index: int, shape_id: int):
    slide = presentation.slides[slide_index]
    for shape, transform in iter_shapes_with_transform(slide.shapes):
        if int(shape.shape_id) == shape_id:
            return slide, shape, transform
    raise ValueError(f"shape not found: {shape_id}")


def validate_normalized(edit: dict, key: str) -> None:
    if key not in edit:
        return
    value = edit[key]
    if (
        not isinstance(value, (int, float))
        or isinstance(value, bool)
        or not math.isfinite(value)
        or value < 0
        or value > 1
    ):
        raise ValueError(f"invalid {key}: {value}")


def replace_text_preserving_style(text_frame, text: str) -> None:
    paragraphs = list(text_frame.paragraphs)
    paragraph_properties = None
    run_properties = None
    if paragraphs:
        p_pr = paragraphs[0]._p.pPr
        if p_pr is not None:
            paragraph_properties = deepcopy(p_pr)
    for paragraph in paragraphs:
        for run in paragraph.runs:
            r_pr = run._r.rPr
            if r_pr is not None:
                run_properties = deepcopy(r_pr)
                break
        if run_properties is not None:
            break

    normalized = text.replace("\r\n", "\n").replace("\r", "\n")
    text_frame.text = normalized
    for paragraph in text_frame.paragraphs:
        if paragraph_properties is not None:
            existing_p_pr = paragraph._p.pPr
            if existing_p_pr is not None:
                paragraph._p.remove(existing_p_pr)
            paragraph._p.insert(0, deepcopy(paragraph_properties))
        if run_properties is not None:
            for run in paragraph.runs:
                existing_r_pr = run._r.rPr
                if existing_r_pr is not None:
                    run._r.remove(existing_r_pr)
                run._r.insert(0, deepcopy(run_properties))


def edit_shape(shape, transform: tuple[float, float, float, float], edit: dict, element: dict, slide_width: int, slide_height: int) -> None:
    element_type = element.get("type")
    if isinstance(edit.get("text"), str):
        if element_type != "text" or not getattr(shape, "has_text_frame", False):
            raise ValueError(f"element does not support text edits: {edit['elementId']}")
        replace_text_preserving_style(shape.text_frame, edit["text"])

    for key in ("x", "y", "w", "h"):
        validate_normalized(edit, key)
    if any(key in edit for key in ("x", "y", "w", "h")):
        offset_x, offset_y, scale_x, scale_y = transform
        x = float(edit.get("x", element["x"]))
        y = float(edit.get("y", element["y"]))
        width = float(edit.get("w", element["w"]))
        height = float(edit.get("h", element["h"]))
        if width <= 0 or height <= 0:
            raise ValueError("element width and height must be positive")
        if scale_x <= 0 or scale_y <= 0:
            raise ValueError("group transform cannot be inverted")
        shape.left = int(round((x * slide_width - offset_x) / scale_x))
        shape.top = int(round((y * slide_height - offset_y) / scale_y))
        shape.width = int(round(width * slide_width / scale_x))
        shape.height = int(round(height * slide_height / scale_y))

    if isinstance(edit.get("fillColor"), str):
        if element_type in ("image", "chart"):
            raise ValueError(f"element does not support fill edits: {edit['elementId']}")
        shape.fill.solid()
        shape.fill.fore_color.rgb = parse_color(edit["fillColor"])

    if isinstance(edit.get("textColor"), str):
        if element_type != "text" or not getattr(shape, "has_text_frame", False):
            raise ValueError(f"element does not support text color edits: {edit['elementId']}")
        color = parse_color(edit["textColor"])
        for paragraph in shape.text_frame.paragraphs:
            for run in paragraph.runs:
                run.font.color.rgb = color


def apply_edits(source: Path, model_path: Path, edits_path: Path) -> dict:
    presentation = Presentation(str(source))
    model = json.loads(model_path.read_text(encoding="utf-8"))
    edits = json.loads(edits_path.read_text(encoding="utf-8"))
    if not isinstance(edits, list):
        raise ValueError("edits must be a JSON array")

    slide_width = int(presentation.slide_width)
    slide_height = int(presentation.slide_height)
    applied = 0
    for edit in edits:
        slide_index = int(edit["slideIndex"])
        element_id = str(edit["elementId"])
        slides = model.get("slides", [])
        if slide_index < 0 or slide_index >= len(slides):
            raise ValueError(f"invalid slide index: {slide_index}")
        element = next(
            (
                item
                for item in slides[slide_index].get("elements", [])
                if item.get("id") == element_id
            ),
            None,
        )
        if element is None:
            raise ValueError(f"element not found: {element_id}")
        shape_id = int(element["shapeId"])
        _, shape, transform = find_shape(presentation, slide_index, shape_id)
        edit_shape(shape, transform, edit, element, slide_width, slide_height)
        applied += 1

    file_descriptor, temporary_name = tempfile.mkstemp(
        prefix=f".{source.stem}.",
        suffix=".editing.pptx",
        dir=source.parent,
    )
    os.close(file_descriptor)
    temporary_path = Path(temporary_name)
    try:
        presentation.save(str(temporary_path))
        temporary_path.replace(source)
    finally:
        if temporary_path.exists():
            temporary_path.unlink()
    return {"applied": applied}


def main() -> int:
    if len(sys.argv) != 4:
        print(
            "usage: presentation_apply.py <source.pptx> <model.json> <edits.json>",
            file=sys.stderr,
        )
        return 2
    result = apply_edits(
        Path(sys.argv[1]).resolve(),
        Path(sys.argv[2]).resolve(),
        Path(sys.argv[3]).resolve(),
    )
    print(json.dumps(result, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
