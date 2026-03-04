#!/bin/bash
set -e

echo "🚀 Installing Mantrix for Kali Linux..."

# Ensure we're running as root or with sudo if possible for system-wide install
if [ "$EUID" -ne 0 ]
  then echo "Please run with sudo to install system-wide (or change the paths for a local install)."
  exit 1
fi

echo "Moving unified Mantrix binary..."
cp target/release/mantrix /usr/local/bin/mantrix
chmod +x /usr/local/bin/mantrix

echo "Creating Desktop entry for Kali Linux..."
cat << 'EOF' > /usr/share/applications/mantrix.desktop
[Desktop Entry]
Name=Mantrix
Comment=Local LLM inference manager
Exec=mantrix gui
Terminal=false
Type=Application
Categories=Development;Utility;
Keywords=AI;LLM;Local;Model;
EOF

echo "✅ Installation complete! You can run 'mantrix' from the command line, or find 'Mantrix' in your application menu."

