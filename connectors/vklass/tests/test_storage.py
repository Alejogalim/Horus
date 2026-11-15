import json
import os
import stat
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from vklass import paths, server, storage  # noqa: E402


class CredentialStorageTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.env = patch.dict(os.environ, {"HORUS_VKLASS_SESSION_DIR": str(self.dir)})
        self.env.start()
        self.previous = (server.username, server.password)
        self.addCleanup(self.restore)

    def restore(self):
        server.username, server.password = self.previous
        self.env.stop()
        self.tmp.cleanup()

    async def test_configure_never_writes_a_credentials_file(self):
        with patch.object(server, "fixtures_enabled", False):
            await server._call(
                "configure",
                {
                    "settings": {},
                    "secrets": {"username": "alice", "password": "hunter2"},
                },
            )

        self.assertEqual((server.username, server.password), ("alice", "hunter2"))
        self.assertFalse((self.dir / "credentials.json").exists())
        self.assertNotIn("hunter2", "".join(p.read_text() for p in self.dir.iterdir() if p.is_file()))

    def test_a_legacy_credentials_file_is_removed(self):
        legacy = self.dir / "credentials.json"
        legacy.write_text(json.dumps({"username": "alice", "password": "hunter2"}))

        storage.remove_legacy_credentials()

        self.assertFalse(legacy.exists())

    @unittest.skipIf(os.name == "nt", "Windows uses the profile ACL instead of modes")
    def test_the_session_folder_and_file_are_private(self):
        storage.save_session({"cookies": []})

        folder = stat.S_IMODE(paths.session_dir().stat().st_mode)
        session_file = stat.S_IMODE(paths.session_file().stat().st_mode)
        self.assertEqual(folder, 0o700)
        self.assertEqual(session_file, 0o600)


if __name__ == "__main__":
    unittest.main()
