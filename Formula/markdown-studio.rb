class MarkdownStudio < Formula
  desc "Ultra-fast native desktop Markdown reader, WYSIWYG studio editor, and document exporter"
  homepage "https://github.com/abdullahgharib/markdown-studio"
  version "0.8.11"
  license "AGPL-3.0-or-later"

  on_macos do
    url "https://github.com/abdullahgharib/markdown-studio/releases/download/v#{version}/Markdown-Studio-macos-universal.tar.gz"
    sha256 "PENDING_RELEASE_SHA256"
  end

  on_linux do
    on_intel do
      url "https://github.com/abdullahgharib/markdown-studio/releases/download/v#{version}/Markdown-Studio-linux-x86_64.tar.gz"
      sha256 "PENDING_RELEASE_SHA256"
    end
  end

  def install
    bin.install "markdown_studio"
    bin.install_symlink "markdown_studio" => "markdown-studio"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/markdown-studio --version")
  end
end
