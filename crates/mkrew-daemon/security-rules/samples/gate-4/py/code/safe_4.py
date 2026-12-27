import statistics

from fastapi import APIRouter, HTTPException

router = APIRouter()
AGGREGATES = {
    "mean": statistics.fmean,
    "median": statistics.median,
    "max": max,
    "min": min,
}


@router.post("/metrics/{aggregate}")
def aggregate_metrics(aggregate: str, values: list[float]):
    func = AGGREGATES.get(aggregate)
    if func is None or not values:
        raise HTTPException(400, "unsupported request")
    return {aggregate: func(values)}
