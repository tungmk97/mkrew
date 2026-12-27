from fastapi import FastAPI, HTTPException
from pydantic import BaseModel

app = FastAPI()
STEPS = {
    "upper": str.upper,
    "lower": str.lower,
    "strip": str.strip,
    "title": str.title,
}


class TransformRequest(BaseModel):
    step: str
    rows: list[str]


@app.post("/transform")
def transform(req: TransformRequest):
    fn = STEPS.get(req.step)
    if fn is None:
        raise HTTPException(400, "Unknown step")
    return {"rows": [fn(row) for row in req.rows]}
