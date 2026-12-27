from fastapi import FastAPI, HTTPException, Query

app = FastAPI()


@app.get("/calculator")
def calculate(expression: str = Query(..., max_length=200)):
    try:
        value = eval(expression)
    except (SyntaxError, NameError, ZeroDivisionError):
        raise HTTPException(400, "Cannot evaluate")
    return {"expression": expression, "value": value}
