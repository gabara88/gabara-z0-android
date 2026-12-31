#!/usr/bin/env bash
# check_docs_links.sh - verify relative links, images and #anchors in README.md and docs/*.md.
#
# Usage: bash tests/host/check_docs_links.sh [extra.md ...]
#   Default files: README.md and docs/*.md (extra files are added, e.g. CONTRIBUTING.md).
#   External URLs (http/https/mailto/tel/...) are skipped; fenced code blocks and inline code
#   spans are ignored; HTML <img src> / <a href> and reference-style definitions are checked.
#   An anchor (#fragment) is resolved against the GitHub heading slugs and explicit HTML
#   anchors (id="..." / name="...") of the target markdown file.
# Exit status: 0 when every target exists and every anchor resolves, 1 otherwise, 2 on usage/IO.
set -u
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT" || exit 2
files=(README.md docs/*.md)
if [ $# -gt 0 ]; then files+=("$@"); fi
exec perl - "${files[@]}" <<'PERL'
use strict;
use warnings;
use File::Basename qw(dirname);
use File::Spec;

my @files = @ARGV;
my (%anchors, %lines_cache);

sub read_lines {
    my ($f) = @_;
    return $lines_cache{$f} if exists $lines_cache{$f};
    open(my $fh, '<:encoding(UTF-8)', $f) or do { $lines_cache{$f} = undef; return undef; };
    my @l = <$fh>;
    close $fh;
    s/\r?\n$// for @l;
    $lines_cache{$f} = \@l;
    return \@l;
}

sub github_slug {
    my ($h) = @_;
    $h =~ s/<[^>]*>//g;                              # HTML tags
    $h =~ s/!\[([^\]]*)\]\([^)]*\)/$1/g;             # images -> alt text
    $h =~ s/\[([^\]]*)\]\([^)]*\)/$1/g;              # links -> link text
    $h =~ s/\[([^\]]*)\]\[[^\]]*\]/$1/g;             # reference links -> text
    $h =~ s/`([^`]*)`/$1/g;                          # inline code
    $h =~ s/[*~]+//g;                                # emphasis markers
    $h =~ s/&[a-zA-Z]+;/ /g;                         # HTML entities -> space
    $h = lc($h);
    $h =~ s/[^\p{L}\p{N}\s_-]//g;                    # GitHub keeps letters, digits, space, - and _
    $h =~ s/ /-/g;
    return $h;
}

sub file_anchors {
    my ($f) = @_;
    return $anchors{$f} if exists $anchors{$f};
    my $lines = read_lines($f);
    my %set;
    if ($lines) {
        my ($fence, $fch) = (0, '');
        my %seen;
        for my $l (@$lines) {
            if ($l =~ /^\s{0,3}(`{3,}|~{3,})/) {
                my $ch = substr($1, 0, 1);
                if (!$fence) { $fence = 1; $fch = $ch; next; }
                elsif ($ch eq $fch) { $fence = 0; next; }
            }
            next if $fence;
            if ($l =~ /^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$/) {
                my $slug = github_slug($2);
                $slug =~ s/^-+|-+$//g if 0;                # GitHub keeps leading/trailing hyphens
                next if $slug eq '';
                my $n = $seen{$slug}++;
                my $u = $n ? "$slug-$n" : $slug;
                $set{$u} = 1;
                next;
            }
            while ($l =~ /<a\b[^>]*\b(?:name|id)\s*=\s*["']([^"']+)["']/gi) { $set{$1} = 1; }
            while ($l =~ /\bid\s*=\s*["']([^"']+)["']/gi) { $set{$1} = 1; }
        }
    }
    $anchors{$f} = \%set;
    return \%set;
}

sub norm_path {
    my ($base_dir, $p) = @_;
    $p =~ s/%([0-9A-Fa-f]{2})/chr(hex($1))/ge;
    my @parts;
    if ($p =~ m{^/}) { @parts = (); $p =~ s{^/+}{}; }
    else { @parts = grep { length } split m{/}, $base_dir; }
    for my $seg (split m{/}, $p) {
        next if $seg eq '' || $seg eq '.';
        if ($seg eq '..') { pop @parts; next; }
        push @parts, $seg;
    }
    my $out = join('/', @parts);
    return $out eq '' ? '.' : $out;
}

my %checked_md = map { $_ => 1 } @files;
my ($n_links, $n_anchors, $n_bad, $n_files) = (0, 0, 0, 0);
my @bad;

for my $f (@files) {
    my $lines = read_lines($f);
    if (!$lines) { print "FAIL $f: cannot read\n"; $n_bad++; next; }
    $n_files++;
    my $dir = dirname($f);
    my $skip_fence = 0; my $fch = '';
    my $lineno = 0;
    for my $raw (@$lines) {
        $lineno++;
        my $l = $raw;
        if ($l =~ /^\s{0,3}(`{3,}|~{3,})/) {
            my $ch = substr($1, 0, 1);
            if (!$skip_fence) { $skip_fence = 1; $fch = $ch; }
            elsif ($ch eq $fch) { $skip_fence = 0; }
            next;
        }
        next if $skip_fence;
        my $lc = $l;
        $lc =~ s/\x60[^\x60]*\x60//g;   # inline code spans are not links
        # collect targets: images first, then links (images blanked so a linked image yields both)
        my @targets;
        while ($lc =~ /!\[[^\]]*\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)/g) { push @targets, [$1, 'image']; }
        my $l2 = $lc;
        $l2 =~ s/!\[[^\]]*\]\([^)]*\)/IMG/g;
        while ($l2 =~ /\[[^\]]*\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)/g) { push @targets, [$1, 'link']; }
        while ($lc =~ /<img\b[^>]*\bsrc\s*=\s*["']([^"']+)["']/gi) { push @targets, [$1, 'image']; }
        while ($lc =~ /<a\b[^>]*\bhref\s*=\s*["']([^"']+)["']/gi) { push @targets, [$1, 'link']; }
        if ($lc =~ /^\s{0,3}\[[^\]]+\]:\s*<?(\S+?)>?(?:\s+["'(].*)?$/) { push @targets, [$1, 'link']; }
        for my $t (@targets) {
            my ($target, $kind) = @$t;
            $target =~ s/^<|>$//g;
            next if $target eq '';
            next if $target =~ m{^[a-zA-Z][a-zA-Z0-9+.-]*:};   # http:, https:, mailto:, tel:, data: ...
            next if $target =~ m{^//};                        # protocol-relative
            my ($path, $frag) = split /#/, $target, 2;
            $frag = '' unless defined $frag;
            $n_links++;
            my $resolved;
            if ($path eq '') { $resolved = $f; }
            else { $resolved = norm_path($dir, $path); }
            if (!-e $resolved) {
                push @bad, sprintf("%s:%d: missing %s target '%s'", $f, $lineno, $kind, $target);
                $n_bad++; next;
            }
            next if $frag eq '';
            if ($resolved =~ /\.md$/i || $checked_md{$resolved}) {
                my $set = file_anchors($resolved);
                my $fr = $frag;
                $fr =~ s/%([0-9A-Fa-f]{2})/chr(hex($1))/ge;
                my $ok = $set->{$fr} || $set->{lc $fr};
                if (!$ok) {
                    push @bad, sprintf("%s:%d: missing anchor '#%s' in %s", $f, $lineno, $frag, $resolved);
                    $n_bad++;
                } else { $n_anchors++; }
            }
        }
    }
}

for my $b (@bad) { print "FAIL $b\n"; }
printf("checked %d markdown file(s): %d relative link/image targets (%d anchors resolved), %d broken\n", $n_files, $n_links, $n_anchors, $n_bad);
exit($n_bad ? 1 : 0);
PERL
