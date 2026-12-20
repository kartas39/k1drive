#!/usr/bin/env python3
"""The tests of wallet_relay.py by itself."""

import os
import socket
import subprocess
import tempfile

from wallet_relay import Relay, build_introduction


def test_a_caller_is_introduced_after_an_authentication_that_came_in_pieces():
    wallet, wallet_end = socket.socketpair()
    bus, bus_end = socket.socketpair()
    relay = Relay(wallet, bus)
    relay.carry(wallet, b"\0AUTH EXTERNAL\r\nBEG")
    relay.carry(wallet, b"IN\r\n")
    assert bus_end.recv(1024) == b"\0AUTH EXTERNAL\r\nBEGIN\r\n"
    relay.carry(bus, build_introduction(":1.7").replace(b"GetAll", b"Delete"))
    assert wallet_end.recv(1024) == build_introduction(":1.7")


def test_the_relay_ends_with_the_failure_of_the_wallet():
    relay = os.path.join(os.path.dirname(__file__), "wallet_relay.py")
    for wallet, status in (("exit 0", 0), ("exit 3", 3), ("kill -ABRT $$", 134)):
        with tempfile.TemporaryDirectory() as directory:
            command = [relay, "unix:path=/nonexistent", "sh", "-c", wallet]
            ended = subprocess.run(command, env={**os.environ, "XDG_RUNTIME_DIR": directory}, stderr=subprocess.DEVNULL)
            assert ended.returncode == status, (wallet, ended.returncode)


test_a_caller_is_introduced_after_an_authentication_that_came_in_pieces()
test_the_relay_ends_with_the_failure_of_the_wallet()
