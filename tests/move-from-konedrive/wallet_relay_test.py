#!/usr/bin/env python3
"""The wallet's authentication comes in pieces: the relay still sees its end, and introduces a
caller before its first call."""

import socket

from wallet_relay import Relay, build_introduction

wallet, wallet_end = socket.socketpair()
bus, bus_end = socket.socketpair()
relay = Relay(wallet, bus)

relay.carry(wallet, b"\0AUTH EXTERNAL\r\nBEG")
relay.carry(wallet, b"IN\r\n")
assert bus_end.recv(1024) == b"\0AUTH EXTERNAL\r\nBEGIN\r\n"

relay.carry(bus, build_introduction(":1.7").replace(b"GetAll", b"Delete"))
assert wallet_end.recv(1024) == build_introduction(":1.7")
