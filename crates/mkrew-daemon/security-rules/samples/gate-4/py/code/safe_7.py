from fastapi import APIRouter
from sqlalchemy import text
from sqlalchemy.ext.asyncio import create_async_engine

router = APIRouter()
engine = create_async_engine("postgresql+asyncpg://app@db/portal")


class Evaluator:
    async def eval(self, score: str) -> int:
        async with engine.connect() as conn:
            stmt = text("SELECT COUNT(*) FROM reviews WHERE grade = :grade")
            return await conn.scalar(stmt, {"grade": score})


@router.get("/reviews/eval")
async def eval_reviews(score: str):
    return {"count": await Evaluator().eval(score)}
