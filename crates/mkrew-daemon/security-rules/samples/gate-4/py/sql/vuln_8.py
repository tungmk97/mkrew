import asyncpg
from fastapi import APIRouter, HTTPException, Request

router = APIRouter()


@router.patch("/profiles/{profile_id}")
async def patch_profile(profile_id: int, request: Request):
    changes = await request.json()
    if not changes:
        raise HTTPException(400, "nothing to update")
    columns = list(changes)
    assignments = ", ".join(f"{col} = ${i}" for i, col in enumerate(columns, start=2))
    conn = await asyncpg.connect(database="portal")
    try:
        sql = f"UPDATE profiles SET {assignments} WHERE id = $1"
        await conn.execute(sql, profile_id, *changes.values())
    finally:
        await conn.close()
    return {"updated": columns}
