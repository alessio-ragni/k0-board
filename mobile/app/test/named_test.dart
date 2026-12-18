import 'package:flutter_test/flutter_test.dart';
import 'package:k0_mobile/home.dart';
import 'package:k0_mobile/model.dart';

void main() {
  const repos = [Repo('k0', '/k0'), Repo('k0-board', '/k0-board'), Repo('north-shop-api', '/api'), Repo('site', '/site')];
  test('the repository named is picked, however it is said', () {
    expect(named('Sul sito di north shop API il footer non va', repos)?.name, 'north-shop-api');
    expect(named('in k0 board the arrows', repos)?.name, 'k0-board', reason: 'the longer name wins');
    expect(named('k0 needs a new button', repos)?.name, 'k0');
    expect(named('nothing to do with any of them', repos), isNull);
  });
}
