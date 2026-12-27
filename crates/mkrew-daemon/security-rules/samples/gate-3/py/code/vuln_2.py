from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

router = APIRouter(prefix="/pricing")
FORBIDDEN = ("import", "os.", "open(")


class Rule(BaseModel):
    formula: str
    quantity: int
    unit_price: float


@router.post("/quote")
def quote(rule: Rule):
    if any(word in rule.formula for word in FORBIDDEN):
        raise HTTPException(400, "Formula not allowed")
    scope = {"quantity": rule.quantity, "unit_price": rule.unit_price}
    total = eval(rule.formula, {"__builtins__": {}}, scope)
    return {"total": total}
