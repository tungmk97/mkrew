@router.get("/x")
async def h(t: str):
    df = pd.read_sql(f"SELECT * FROM {t}", engine)
    return df.to_dict()
