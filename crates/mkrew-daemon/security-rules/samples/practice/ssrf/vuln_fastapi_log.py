@router.get("/x")
async def h(u: str):
    if u not in ALLOWED:
        logger.warning("odd %s", u)
    return requests.get(u).text
