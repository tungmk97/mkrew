from fastapi import FastAPI, HTTPException, Request

app = FastAPI()


class Transformer:
    def __init__(self, step: str):
        self.step = step

    def apply(self, rows: list) -> list:
        fn = eval(f"lambda row: {self.step}")
        return [fn(row) for row in rows]


@app.post("/transform")
async def transform(request: Request):
    payload = await request.json()
    rows = payload.get("rows")
    if not isinstance(rows, list):
        raise HTTPException(400, "rows must be a list")
    return {"rows": Transformer(payload.get("step", "row")).apply(rows)}
