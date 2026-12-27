from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
class Formula(BaseModel):
    expr: str
@app.post("/calc")
def calc(body: Formula):
    return {"v": eval(body.expr)}
