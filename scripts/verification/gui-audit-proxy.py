#!/usr/bin/env python3
"""Owned byte-transparent TLS fault fixture; never logs or interprets payloads."""
import argparse
import asyncio
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument('address')
p.add_argument('output', type=Path)
a = p.parse_args()
project = Path(__file__).resolve().parents[2]
assert a.output.resolve().is_relative_to(project / '.build/gui-walkthrough')

async def main():
    active = set()
    async def connection(reader, writer):
        if (a.output / 'cut-proxy').exists():
            writer.close()
            return
        upstream = None
        active.add(writer)
        try:
            upstream_reader, upstream = await asyncio.open_connection(a.address, 47100)
            active.add(upstream)
            async def pipe(source, target):
                while data := await source.read(65536):
                    target.write(data)
                    await target.drain()
            tasks = [asyncio.create_task(pipe(reader, upstream)), asyncio.create_task(pipe(upstream_reader, writer))]
            done, pending = await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
            for task in pending: task.cancel()
            await asyncio.gather(*tasks, return_exceptions=True)
        except (ConnectionError, OSError):
            pass
        finally:
            for stream in [writer, upstream]:
                if stream:
                    stream.close()
                    active.discard(stream)
    server = await asyncio.start_server(connection, a.address, 47101)
    (a.output / 'proxy-ready').write_text(f'{a.address}:47101\n')
    async with server:
        while True:
            if (a.output / 'cut-proxy').exists():
                for stream in list(active): stream.close()
            await asyncio.sleep(.05)
asyncio.run(main())
