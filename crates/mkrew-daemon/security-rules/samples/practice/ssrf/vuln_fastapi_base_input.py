@router.get("/x")
async def h(u: str):
    return requests.get(f"{u}/api").text
