from fastapi import APIRouter, Cookie, HTTPException

router = APIRouter()


class Transformer:
    prefix = "lambda row: "

    def __init__(self, body: str):
        self.func = eval(self.prefix + body)

    def apply(self, rows: list[dict]) -> list:
        return [self.func(row) for row in rows]


@router.post("/transform")
def transform(rows: list[dict], mapping: str = Cookie("row")):
    if not mapping.startswith("row"):
        raise HTTPException(400, "mapping must use row")
    return {"result": Transformer(mapping).apply(rows)}
