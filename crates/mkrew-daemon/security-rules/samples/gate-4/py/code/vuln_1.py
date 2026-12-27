from fastapi import APIRouter, HTTPException

router = APIRouter()


@router.get("/calc")
def calculate(expression: str):
    try:
        value = eval(expression)
    except (SyntaxError, NameError, ZeroDivisionError) as exc:
        raise HTTPException(400, str(exc))
    return {"expression": expression, "value": value}
