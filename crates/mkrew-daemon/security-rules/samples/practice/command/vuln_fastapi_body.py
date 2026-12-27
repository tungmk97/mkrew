import os
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
class Job(BaseModel):
    name: str
@app.post("/jobs")
async def run(job: Job):
    os.system("convert " + job.name)
    return {"ok": True}
