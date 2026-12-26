from fastapi import APIRouter, HTTPException
from pydantic import BaseModel
from sqlalchemy import create_engine, text

router = APIRouter()
engine = create_engine("sqlite:///./jobs.db")


class CommandIn(BaseModel):
    command: str
    requested_by: str


@router.post("/robot/commands", status_code=201)
def queue_command(body: CommandIn):
    if body.command not in {"dock", "undock", "pause", "resume"}:
        raise HTTPException(400, "Unknown command")
    statement = text("INSERT INTO commands (name, requested_by) VALUES (:name, :who)")
    with engine.begin() as conn:
        conn.execute(statement, {"name": body.command, "who": body.requested_by})
    return {"queued": body.command}
