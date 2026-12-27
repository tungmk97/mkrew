@router.get("/x")
async def h(k: str, redis=Depends(get_redis)):
    return await redis.get(k)
