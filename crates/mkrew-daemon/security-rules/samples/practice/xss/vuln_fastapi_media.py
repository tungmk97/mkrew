@router.get("/x")
async def h(q: str):
    return Response(content="<p>" + q + "</p>", media_type="text/html")
