from fastapi import APIRouter, Form, HTTPException

router = APIRouter()
BANNED = ("import", "open", "exec", "os.")


@router.post("/pricing/formula")
def apply_formula(formula: str = Form(...), base: float = Form(...)):
    lowered = formula.lower()
    if any(word in lowered for word in BANNED):
        raise HTTPException(400, "formula not allowed")
    price = eval(formula, {"__builtins__": {}}, {"base": base})
    return {"price": float(price)}
