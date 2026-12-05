class MarkdownStudio < Formula
  desc "Ultra-fast native desktop Markdown reader, WYSIWYG studio editor, and document exporter"
  homepage "https://github.com/abdullahgharib/markdown-studio"
  version "0.8.11"
  license "AGPL-3.0-or-later"

  on_macos do
    url "https://github.com/abdullahgharib/markdown-studio/releases/download/v#{version}/Markdown-Studio-macos-universal.tar.gz"
    sha256 "3b3bc454bab8c3e746e629c0b45d1a7efd686b6455481638b6f8146f6989fe35"
  end

  on_linux do
    on_intel do
      url "https://github.com/abdullahgharib/markdown-studio/releases/download/v#{version}/Markdown-Studio-linux-x86_64.tar.gz"
      sha256 "d65ca8dcedb3e79061d9d744359a18e01f7469b95a42c513f170984463966690"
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
