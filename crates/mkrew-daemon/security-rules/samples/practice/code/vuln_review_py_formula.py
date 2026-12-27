from fastapi import APIRouter
from pydantic import BaseModel
router = APIRouter()

class Metric(BaseModel):
    formula: str
    values: dict[str, float]

@router.post("/metrics/compute")
def compute(metric: Metric):
    allowed = {"abs": abs, "min": min, "max": max}
    return {"value": eval(metric.formula, {"__builtins__": allowed}, metric.values)}
