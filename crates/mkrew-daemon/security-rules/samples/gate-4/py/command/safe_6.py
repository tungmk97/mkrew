from fastapi import APIRouter, Depends
from sqlalchemy import text
from sqlalchemy.orm import Session

from .database import get_session

router = APIRouter()


class CommandLog:
    def __init__(self, session: Session):
        self.session = session

    def execute(self, command: str, operator: str) -> None:
        stmt = text("INSERT INTO command_log (command, operator) VALUES (:c, :o)")
        self.session.execute(stmt, {"c": command, "o": operator})
        self.session.commit()


@router.post("/console/history")
def remember(command: str, operator: str, session: Session = Depends(get_session)):
    CommandLog(session).execute(command, operator)
    return {"stored": True}
